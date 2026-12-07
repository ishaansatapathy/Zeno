//! Online maintenance for the envelope around each video's content key.

use sqlx::{Connection, PgConnection, PgExecutor};
use uuid::Uuid;
use zeno_core::keyvault::{KeyVault, KeyVaultError};

const ROTATION_LOCK: i64 = 6246639512040;
pub const MAX_BATCH: u32 = 1_000;

#[derive(Debug, thiserror::Error)]
pub enum RotationError {
    #[error("another content-key rotation is running")]
    Busy,
    #[error("batch size must be between 1 and {MAX_BATCH}")]
    BatchSize,
    #[error("wrapping version {0} is absent from the configured keyring")]
    MissingVersion(u8),
    #[error("wrapping version {0} has been retired")]
    Retired(u8),
    #[error("cannot retire the active wrapping version")]
    Active,
    #[error("cannot retire version {version}: {remaining} wrapped keys still use it")]
    VersionInUse { version: u8, remaining: i64 },
    #[error("could not rewrap video {video}: {source}")]
    Blob { video: Uuid, source: KeyVaultError },
    #[error(transparent)]
    Database(#[from] sqlx::Error),
}

#[derive(Debug, sqlx::FromRow)]
pub struct VersionStatus {
    pub version: i32,
    pub remaining: i64,
    pub retired: bool,
}

pub async fn status(db: &mut PgConnection) -> Result<Vec<VersionStatus>, RotationError> {
    let rows = sqlx::query_as(
        "with counts as (
             select get_byte(wrapped_key,0) as version,count(*) as remaining
             from video_keys group by 1
         )
         select coalesce(c.version,r.version) as version,
                coalesce(c.remaining,0) as remaining,r.version is not null as retired
         from counts c full join content_key_retirements r using(version) order by 1",
    )
    .fetch_all(db)
    .await?;
    Ok(rows)
}

pub async fn ensure_writable_version(
    db: impl PgExecutor<'_>,
    version: u8,
) -> Result<(), RotationError> {
    let writable: bool = sqlx::query_scalar(
        "select exists(select 1 from content_key_wrap_versions where version=$1)",
    )
    .bind(i32::from(version))
    .fetch_one(db)
    .await?;
    if !writable {
        return Err(RotationError::Retired(version));
    }
    Ok(())
}

#[derive(Debug)]
pub struct BatchProgress {
    pub source: u8,
    pub active: u8,
    pub total_rewrapped: u64,
}

/// Use a dedicated connection. The advisory lock is released by the server if the CLI exits
/// or loses its connection. Earlier committed batches remain usable after an interruption.
pub async fn rewrap(
    db: &mut PgConnection,
    vault: &KeyVault,
    batch_size: u32,
    mut progress: impl FnMut(BatchProgress),
) -> Result<u64, RotationError> {
    if !(1..=MAX_BATCH).contains(&batch_size) {
        return Err(RotationError::BatchSize);
    }
    let locked: bool = sqlx::query_scalar("select pg_try_advisory_lock($1)")
        .bind(ROTATION_LOCK)
        .fetch_one(&mut *db)
        .await?;
    if !locked {
        return Err(RotationError::Busy);
    }
    let result = rewrap_locked(db, vault, i64::from(batch_size), &mut progress).await;
    let unlocked = sqlx::query("select pg_advisory_unlock($1)")
        .bind(ROTATION_LOCK)
        .execute(db)
        .await;
    let count = result?;
    unlocked?;
    Ok(count)
}

async fn rewrap_locked(
    db: &mut PgConnection,
    vault: &KeyVault,
    batch_size: i64,
    progress: &mut impl FnMut(BatchProgress),
) -> Result<u64, RotationError> {
    let active = vault.active_version();
    ensure_writable_version(&mut *db, active).await?;
    let versions = status(db).await?;
    for row in &versions {
        let version = row.version as u8;
        if row.remaining > 0 && !vault.has_version(version) {
            return Err(RotationError::MissingVersion(version));
        }
    }
    let mut total = 0;
    for row in versions
        .into_iter()
        .filter(|row| row.version != i32::from(active) && row.remaining > 0)
    {
        loop {
            let mut tx = db.begin().await?;
            sqlx::query("set local lock_timeout = '3s'")
                .execute(&mut *tx)
                .await?;
            sqlx::query("set local statement_timeout = '30s'")
                .execute(&mut *tx)
                .await?;
            let rows: Vec<(Uuid, Vec<u8>)> = sqlx::query_as(
                "select video_id,wrapped_key from video_keys
                 where get_byte(wrapped_key,0)=$1 order by video_id limit $2 for update",
            )
            .bind(row.version)
            .bind(batch_size)
            .fetch_all(&mut *tx)
            .await?;
            if rows.is_empty() {
                tx.commit().await?;
                break;
            }
            let ids: Vec<_> = rows.iter().map(|(id, _)| *id).collect();
            let sealed: Vec<_> = rows
                .iter()
                .map(|(video, wrapped)| {
                    vault
                        .rewrap(*video, wrapped)
                        .map_err(|source| RotationError::Blob {
                            video: *video,
                            source,
                        })
                })
                .collect::<Result<_, _>>()?;
            sqlx::query(
                "update video_keys k set wrapped_key=replacements.blob
                 from unnest($1::uuid[], $2::bytea[]) as replacements(video_id,blob)
                 where k.video_id=replacements.video_id",
            )
            .bind(ids)
            .bind(sealed)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            total += rows.len() as u64;
            progress(BatchProgress {
                source: row.version as u8,
                active,
                total_rewrapped: total,
            });
        }
    }
    Ok(total)
}

/// Records a permanent database fence only when all existing wrappers have moved off the version.
pub async fn retire(
    db: &mut PgConnection,
    vault: &KeyVault,
    version: u8,
) -> Result<(), RotationError> {
    if version == vault.active_version() {
        return Err(RotationError::Active);
    }
    if !vault.has_version(version) {
        return Err(RotationError::MissingVersion(version));
    }
    let mut tx = db.begin().await?;
    sqlx::query("set transaction isolation level read committed")
        .execute(&mut *tx)
        .await?;
    let locked: bool = sqlx::query_scalar("select pg_try_advisory_xact_lock($1)")
        .bind(ROTATION_LOCK)
        .fetch_one(&mut *tx)
        .await?;
    if !locked {
        return Err(RotationError::Busy);
    }
    sqlx::query("set local lock_timeout = '3s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("lock table video_keys in share row exclusive mode")
        .execute(&mut *tx)
        .await?;
    let remaining: i64 =
        sqlx::query_scalar("select count(*) from video_keys where get_byte(wrapped_key,0)=$1")
            .bind(i32::from(version))
            .fetch_one(&mut *tx)
            .await?;
    if remaining > 0 {
        return Err(RotationError::VersionInUse { version, remaining });
    }
    sqlx::query("delete from content_key_wrap_versions where version=$1")
        .bind(i32::from(version))
        .execute(&mut *tx)
        .await?;
    sqlx::query("insert into content_key_retirements(version) values ($1) on conflict do nothing")
        .bind(i32::from(version))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// What `verify` found.
#[derive(Debug, Default)]
pub struct Verification {
    /// Every wrapped key in the database was tried.
    pub checked: u64,
    /// How many keys each wrapping version holds.
    pub by_version: std::collections::BTreeMap<u8, u64>,
    /// How many could not be opened with the keyring given.
    pub unopenable: u64,
    /// The first few of those, to look at.
    pub examples: Vec<Uuid>,
}

const VERIFY_BATCH: i64 = 500;
const EXAMPLES: usize = 10;

/// Opens every video's wrapped content key with `vault` and reports which cannot be opened. This is how an escrowed
/// copy of the secret is proved to still work: a keyring that opens nothing, or only some of the videos, is found now
/// and not on the day the original is lost. Reads only; no key material is kept or printed.
pub async fn verify(
    db: &mut PgConnection,
    vault: &KeyVault,
) -> Result<Verification, RotationError> {
    let mut report = Verification::default();
    let mut after: Option<Uuid> = None;
    loop {
        let rows: Vec<(Uuid, Vec<u8>)> = sqlx::query_as(
            "select video_id,wrapped_key from video_keys
             where $1::uuid is null or video_id > $1 order by video_id limit $2",
        )
        .bind(after)
        .bind(VERIFY_BATCH)
        .fetch_all(&mut *db)
        .await?;
        let Some((last, _)) = rows.last() else {
            return Ok(report);
        };
        after = Some(*last);
        for (video, wrapped) in &rows {
            report.checked += 1;
            if let Some(version) = wrapped.first() {
                *report.by_version.entry(*version).or_default() += 1;
            }
            if vault.open(*video, wrapped).is_err() {
                report.unopenable += 1;
                if report.examples.len() < EXAMPLES {
                    report.examples.push(*video);
                }
            }
        }
    }
}
