//! The retention schedule (`privacy/retention.rs`) as behaviour: a row one day inside its period survives the cleanup,
//! a row one day outside it does not. Written against the real cleanup, not a copy of its SQL.

use sqlx::PgPool;
use zeno_api::auth::repo::purge_expired;
use zeno_api::privacy::retention::{AUTH_EVENT_DAYS, BACKUP_DAYS, EXPORT_DAYS, OUTBOX_DAYS};

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn the_cleanup_keeps_a_row_one_day_inside_its_period_and_removes_one_day_outside(
    pool: PgPool,
) {
    for (kind, age) in [
        ("inside", AUTH_EVENT_DAYS - 1),
        ("outside", AUTH_EVENT_DAYS + 1),
    ] {
        sqlx::query("insert into auth_events (kind, created_at) values ($1, now() - make_interval(days => $2))")
            .bind(kind)
            .bind(age)
            .execute(&pool)
            .await
            .unwrap();
    }
    for (to, age) in [
        ("inside@example.com", OUTBOX_DAYS - 1),
        ("outside@example.com", OUTBOX_DAYS + 1),
    ] {
        sqlx::query(
            "insert into email_outbox (to_address, subject, body, expires_at, sent_at)
             values ($1, 's', '', now() + interval '1 day', now() - make_interval(days => $2))",
        )
        .bind(to)
        .bind(age)
        .execute(&pool)
        .await
        .unwrap();
    }

    let purged = purge_expired(&pool).await.unwrap();
    assert_eq!(
        (purged.events, purged.emails),
        (1, 1),
        "exactly the rows outside their periods went"
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from auth_events where kind = 'inside'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from auth_events where kind = 'outside'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from email_outbox where to_address = 'inside@example.com'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from email_outbox where to_address = 'outside@example.com'"
        )
        .await,
        0
    );

    // Running it again finds nothing more: the cleanup is safe to repeat and to run from every instance.
    assert_eq!(purge_expired(&pool).await.unwrap(), Default::default());
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn a_personal_data_export_is_made_to_expire_when_the_schedule_says(pool: PgPool) {
    let user = uuid::Uuid::new_v4();
    sqlx::query("insert into users (id, name, email, password_hash, role) values ($1, 'Retention', 'retention@example.com', 'x', 'student')")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("insert into account_exports (user_id) values ($1)")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    let days: f64 = sqlx::query_scalar("select (extract(epoch from (expires_at - requested_at)) / 86400)::float8 from account_exports where user_id = $1")
        .bind(user)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(
        (days - f64::from(EXPORT_DAYS)).abs() < 0.001,
        "an export lives {days} days, the schedule says {EXPORT_DAYS}"
    );
}

/// A deleted account can still exist in a backup, so how long backups are kept is a privacy promise. The backup script
/// refuses to keep them longer than the schedule says; this keeps the two numbers from drifting apart.
#[test]
fn the_backup_job_keeps_backups_no_longer_than_the_schedule_says() {
    let script = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../deploy/backup/backup.sh"
    ))
    .expect("the backup script");
    let line = script
        .lines()
        .find_map(|line| line.strip_prefix("MAX_KEEP_DAYS="))
        .expect("the script states its maximum");
    assert_eq!(line.trim().parse::<i32>().unwrap(), BACKUP_DAYS);
}
