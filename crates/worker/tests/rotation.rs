use sqlx::PgPool;
use uuid::Uuid;
use zeno_core::keyvault::KeyVault;
use zeno_worker::rotation::{self, RotationError};

const FIRST: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
const SECOND: &str = "Hx4dHBsaGRgXFhUUExIREA8ODQwLCgkIBwYFBAMCAQA=";
const KEY: [u8; 16] = *b"content-key-test";

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn interrupted_batches_resume_and_retirement_fences_stale_writers(pool: PgPool) {
    let old = KeyVault::from_secret(FIRST).unwrap();
    let both = KeyVault::from_keyring(&format!("1:{FIRST},2:{SECOND}"), 2).unwrap();
    let retained = KeyVault::from_keyring(&format!("2:{SECOND}"), 2).unwrap();
    let first = Uuid::from_u128(1);
    let second = Uuid::from_u128(2);
    let new = Uuid::from_u128(3);
    let owner:Uuid = sqlx::query_scalar(
        "insert into users(name,email,password_hash,role) values('Rotation','rotation@example.test','fixture','creator') returning id",
    ).fetch_one(&pool).await.unwrap();
    for id in [first, second, new] {
        sqlx::query(
            "insert into videos(id,owner_id,title,original_filename,content_type,size_bytes,part_size,source_key)
             values($1,$2,'Video','video.mp4','video/mp4',1,5242880,$1::text)",
        ).bind(id).bind(owner).execute(&pool).await.unwrap();
    }
    for (video, blob) in [
        (first, old.seal(first, &KEY).unwrap()),
        (second, old.seal(new, &KEY).unwrap()),
        (new, both.seal(new, &KEY).unwrap()),
    ] {
        sqlx::query("insert into video_keys(video_id,wrapped_key,rotation_secs) values($1,$2,30)")
            .bind(video)
            .bind(blob)
            .execute(&pool)
            .await
            .unwrap();
    }
    let mut db = pool.acquire().await.unwrap();
    assert!(matches!(
        rotation::retire(&mut db, &both, 1).await,
        Err(RotationError::VersionInUse { remaining: 2, .. })
    ));
    assert!(matches!(
        rotation::retire(&mut db, &both, 2).await,
        Err(RotationError::Active)
    ));
    let failed = rotation::rewrap(&mut db, &both, 1, |_| {}).await;
    assert!(matches!(failed,Err(RotationError::Blob { video,.. }) if video==second));
    let rows = rotation::status(&mut db).await.unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.version, r.remaining))
            .collect::<Vec<_>>(),
        [(1, 1), (2, 2)]
    );
    sqlx::query("update video_keys set wrapped_key=$2 where video_id=$1")
        .bind(second)
        .bind(old.seal(second, &KEY).unwrap())
        .execute(&mut *db)
        .await
        .unwrap();
    assert_eq!(
        rotation::rewrap(&mut db, &both, 1, |_| {}).await.unwrap(),
        1
    );
    assert_eq!(
        rotation::rewrap(&mut db, &both, 1, |_| {}).await.unwrap(),
        0
    );

    let mut stale = pool.begin().await.unwrap();
    sqlx::query("set transaction isolation level repeatable read")
        .execute(&mut *stale)
        .await
        .unwrap();
    let versions: i64 = sqlx::query_scalar("select count(*) from content_key_wrap_versions")
        .fetch_one(&mut *stale)
        .await
        .unwrap();
    assert_eq!(versions, 255);
    rotation::retire(&mut db, &both, 1).await.unwrap();
    rotation::retire(&mut db, &both, 1).await.unwrap();
    let stale_write = sqlx::query("update video_keys set wrapped_key=$2 where video_id=$1")
        .bind(first)
        .bind(old.seal(first, &KEY).unwrap())
        .execute(&mut *stale)
        .await;
    assert!(
        stale_write.is_err(),
        "an old snapshot must not restore a retired version"
    );
    stale.rollback().await.unwrap();
    let rows: Vec<(Uuid, Vec<u8>, Option<i32>)> =
        sqlx::query_as("select video_id,wrapped_key,rotation_secs from video_keys")
            .fetch_all(&mut *db)
            .await
            .unwrap();
    for (id, blob, rotation) in rows {
        assert_eq!(retained.open(id, &blob).unwrap(), KEY);
        assert_eq!(rotation, Some(30));
    }
    let retired_row = rotation::status(&mut db).await.unwrap().remove(0);
    assert_eq!(
        (
            retired_row.version,
            retired_row.remaining,
            retired_row.retired
        ),
        (1, 0, true)
    );
}

/// Adds `count` videos, each with its key sealed by `vault`, and returns their ids.
async fn videos_with_keys(pool: &PgPool, vault: &KeyVault, count: u128) -> Vec<Uuid> {
    let owner: Uuid = sqlx::query_scalar(
        "insert into users(name,email,password_hash,role) values('Escrow',$1,'fixture','creator') returning id",
    )
    .bind(format!("escrow-{}@example.test", Uuid::new_v4()))
    .fetch_one(pool)
    .await
    .unwrap();
    let mut ids = Vec::new();
    for _ in 0..count {
        let id = Uuid::new_v4();
        sqlx::query(
            "insert into videos(id,owner_id,title,original_filename,content_type,size_bytes,part_size,source_key)
             values($1,$2,'Video','video.mp4','video/mp4',1,5242880,$1::text)",
        )
        .bind(id)
        .bind(owner)
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("insert into video_keys(video_id,wrapped_key,rotation_secs) values($1,$2,30)")
            .bind(id)
            .bind(vault.seal(id, &KEY).unwrap())
            .execute(pool)
            .await
            .unwrap();
        ids.push(id);
    }
    ids
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn verify_tries_every_key_across_pages_and_only_the_right_keyring_passes(pool: PgPool) {
    let first = KeyVault::from_secret(FIRST).unwrap();
    // More than one page of keys.
    videos_with_keys(&pool, &first, 520).await;
    let mut db = pool.acquire().await.unwrap();

    let good = rotation::verify(&mut db, &first).await.unwrap();
    assert_eq!((good.checked, good.unopenable), (520, 0));
    assert_eq!(good.by_version.get(&1), Some(&520));

    let wrong = KeyVault::from_secret(SECOND).unwrap();
    let bad = rotation::verify(&mut db, &wrong).await.unwrap();
    assert_eq!((bad.checked, bad.unopenable), (520, 520));
    assert_eq!(bad.examples.len(), 10);
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn verify_finds_a_missing_version_a_damaged_blob_and_a_swapped_one(pool: PgPool) {
    let first = KeyVault::from_secret(FIRST).unwrap();
    let both = KeyVault::from_keyring(&format!("1:{FIRST},2:{SECOND}"), 2).unwrap();
    let old = videos_with_keys(&pool, &first, 3).await;
    videos_with_keys(&pool, &both, 2).await;
    let mut db = pool.acquire().await.unwrap();

    // An escrow copy that was made before the rotation holds only version 1.
    let stale = rotation::verify(&mut db, &first).await.unwrap();
    assert_eq!((stale.checked, stale.unopenable), (5, 2));

    // A damaged blob.
    sqlx::query("update video_keys set wrapped_key=set_byte(wrapped_key,20,get_byte(wrapped_key,20)#1) where video_id=$1")
        .bind(old[0])
        .execute(&mut *db)
        .await
        .unwrap();
    let damaged = rotation::verify(&mut db, &both).await.unwrap();
    assert_eq!(damaged.unopenable, 1);
    assert_eq!(damaged.examples, vec![old[0]]);

    // A blob moved to another video's row does not open: each is bound to its video.
    let blob: Vec<u8> = sqlx::query_scalar("select wrapped_key from video_keys where video_id=$1")
        .bind(old[1])
        .fetch_one(&mut *db)
        .await
        .unwrap();
    sqlx::query("update video_keys set wrapped_key=$2 where video_id=$1")
        .bind(old[2])
        .bind(blob)
        .execute(&mut *db)
        .await
        .unwrap();
    let swapped = rotation::verify(&mut db, &both).await.unwrap();
    assert_eq!(swapped.unopenable, 2);
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn verify_of_an_empty_database_checks_nothing(pool: PgPool) {
    let mut db = pool.acquire().await.unwrap();
    let report = rotation::verify(&mut db, &KeyVault::from_secret(FIRST).unwrap())
        .await
        .unwrap();
    assert_eq!((report.checked, report.unopenable), (0, 0));
}
