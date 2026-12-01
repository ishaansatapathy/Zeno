use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{Acquire, FromRow};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::mail::OutgoingEmail;
use crate::state::AppState;

const POLL: Duration = Duration::from_secs(15);
const STORAGE_TIMEOUT: Duration = Duration::from_secs(25);
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_ATTEMPTS: i32 = 5;
pub const DOWNLOAD_SECONDS: u64 = 300;

#[derive(Clone, FromRow)]
pub struct ExportRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub requested_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub ready_at: Option<DateTime<Utc>>,
    pub failed_at: Option<DateTime<Utc>>,
    attempts: i32,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ExportState {
    Pending,
    Ready,
    Failed,
}

#[derive(Serialize, ToSchema)]
pub struct ExportStatus {
    pub id: Uuid,
    pub status: ExportState,
    pub requested_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

impl From<ExportRow> for ExportStatus {
    fn from(row: ExportRow) -> Self {
        Self {
            id: row.id,
            status: if row.ready_at.is_some() {
                ExportState::Ready
            } else if row.failed_at.is_some() {
                ExportState::Failed
            } else {
                ExportState::Pending
            },
            requested_at: row.requested_at,
            expires_at: row.expires_at,
        }
    }
}

pub fn key(id: Uuid) -> String {
    format!("private/exports/{id}.json")
}

pub async fn request(db: &sqlx::PgPool, user: Uuid) -> Result<Option<ExportRow>, sqlx::Error> {
    if let Some(row) = current(db, user).await? {
        if row.failed_at.is_none() {
            return Ok(Some(row));
        }
    }
    let mut tx = db.begin().await?;
    sqlx::query(
        "insert into account_exports(user_id) values($1)
         on conflict(user_id) do update set failed_at=null, attempts=0, next_attempt_at=clock_timestamp()
         where account_exports.failed_at is not null and account_exports.expires_at>clock_timestamp()",
    )
    .bind(user)
    .execute(&mut *tx)
    .await?;
    let row = sqlx::query_as("select * from account_exports where user_id=$1 and expires_at>now()")
        .bind(user)
        .fetch_optional(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn current(db: &sqlx::PgPool, user: Uuid) -> Result<Option<ExportRow>, sqlx::Error> {
    sqlx::query_as("select * from account_exports where user_id=$1 and expires_at>now()")
        .bind(user)
        .fetch_optional(db)
        .await
}

pub fn spawn_periodic(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(POLL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            if let Err(err) = run_once(&state).await {
                tracing::error!(error = ?err, "account export processing failed");
            }
            if let Err(err) = purge_expired(&state).await {
                tracing::error!(error = ?err, "account export retention failed");
            }
        }
    });
}

pub async fn run_once(state: &AppState) -> Result<bool, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let row = sqlx::query_as::<_, ExportRow>(
        "select * from account_exports
         where ready_at is null and failed_at is null and next_attempt_at<=now() and expires_at>now()
         order by next_attempt_at, id limit 1 for update skip locked",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Ok(false);
    };

    // Hold the claim until the object and email are settled. A retry uses the same key and
    // the same row. The savepoint lets a failed query roll back without losing the claim.
    let mut work = tx.begin().await?;
    if build(state, &mut work, &row).await.is_ok() {
        work.commit().await?;
        tx.commit().await?;
        crate::outbox::kick(state);
    } else {
        work.rollback().await?;
        let attempts = row.attempts + 1;
        tracing::warn!(export = %row.id, attempts, "account export attempt failed");
        sqlx::query(
            "update account_exports set attempts=$2,
             next_attempt_at=clock_timestamp()+make_interval(mins=>$2),
             failed_at=case when $2 >= $3 then clock_timestamp() end where id=$1",
        )
        .bind(row.id)
        .bind(attempts)
        .bind(MAX_ATTEMPTS)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
    }
    Ok(true)
}

async fn build(
    state: &AppState,
    db: &mut sqlx::PgConnection,
    row: &ExportRow,
) -> anyhow::Result<()> {
    sqlx::query("set local statement_timeout='15s'")
        .execute(&mut *db)
        .await?;
    let email: String = sqlx::query_scalar(
        "select email from users where id=$1 and email is not null and email_verified_at is not null",
    )
    .bind(row.user_id)
    .fetch_one(&mut *db)
    .await?;
    let body: String = sqlx::query_scalar(include_str!("export.sql"))
        .bind(row.user_id)
        .fetch_one(&mut *db)
        .await?;
    anyhow::ensure!(
        body.len() <= MAX_BYTES,
        "export exceeds the archive size limit"
    );
    tokio::time::timeout(
        STORAGE_TIMEOUT,
        state
            .store
            .put_private_json(&key(row.id), body.into_bytes()),
    )
    .await??;
    let ttl = row.expires_at - Utc::now();
    anyhow::ensure!(ttl > chrono::Duration::zero(), "export expired");
    crate::outbox::enqueue_in(
        db,
        OutgoingEmail {
            to: email,
            subject: "Your Zeno data export is ready".into(),
            text: format!(
                "Sign in to Zeno to download your personal data before the export expires.\n\n{}/settings#privacy",
                state.config.client_origin
            ),
        },
        ttl,
    )
    .await?;
    sqlx::query("update account_exports set ready_at=clock_timestamp() where id=$1")
        .bind(row.id)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn purge_expired(state: &AppState) -> Result<bool, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    let id = sqlx::query_scalar::<_, Uuid>(
        "select id from account_exports where expires_at<=now() and next_attempt_at<=now()
         order by expires_at, id limit 1 for update skip locked",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = id else {
        return Ok(false);
    };
    let deleted = tokio::time::timeout(STORAGE_TIMEOUT, state.store.delete(&key(id))).await;
    if matches!(deleted, Ok(Ok(()))) {
        sqlx::query("delete from account_exports where id=$1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    } else {
        tracing::warn!(export = %id, "expired export object could not be removed");
        sqlx::query(
            "update account_exports set next_attempt_at=now()+interval '5 minutes' where id=$1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}
