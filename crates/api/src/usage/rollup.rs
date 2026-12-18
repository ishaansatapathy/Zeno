use std::time::Duration;

use chrono::{NaiveDate, Utc};
use sqlx::PgPool;

/// Raw playback events are kept about 90 days; a day older than this cannot be rebuilt from them.
pub const REBUILDABLE_DAYS: i64 = 85;

/// Rebuilds yesterday and today every hour: today's numbers are partial and are replaced as the day goes on.
pub fn spawn_periodic(db: PgPool) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            let today = Utc::now().date_naive();
            for day in [today.pred_opt().unwrap_or(today), today] {
                if let Err(error) = run_day(&db, day).await {
                    tracing::error!(%error, %day, "usage rollup failed");
                }
            }
        }
    });
}

#[derive(Debug)]
pub enum RollupError {
    /// The raw events for this day are gone, so the numbers would come out as zero and replace real ones.
    TooOld(NaiveDate),
    /// Not a day yet.
    Future(NaiveDate),
    Db(sqlx::Error),
}

impl std::fmt::Display for RollupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooOld(day) => write!(
                f,
                "{day} is more than {REBUILDABLE_DAYS} days ago: its raw events are no longer kept, so it cannot be rebuilt"
            ),
            Self::Future(day) => write!(f, "{day} has not happened yet"),
            Self::Db(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for RollupError {}

impl From<sqlx::Error> for RollupError {
    fn from(err: sqlx::Error) -> Self {
        Self::Db(err)
    }
}

/// Rebuilds one UTC day for every creator, in one transaction: the day's rows are deleted and made again from the
/// source tables, so it can be run twice, late, or after a correction, and gives the same answer. Two instances running
/// it together take turns.
pub async fn run_day(db: &PgPool, day: NaiveDate) -> Result<(), RollupError> {
    let today = Utc::now().date_naive();
    if day > today {
        return Err(RollupError::Future(day));
    }
    if (today - day).num_days() > REBUILDABLE_DAYS {
        return Err(RollupError::TooOld(day));
    }
    let mut tx = db.begin().await?;
    sqlx::query("set local statement_timeout = '120s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("select pg_advisory_xact_lock(6246639512037)")
        .execute(&mut *tx)
        .await?;
    sqlx::query("delete from usage_daily where day = $1")
        .bind(day)
        .execute(&mut *tx)
        .await?;
    // Viewer-seconds: the events are milliseconds, bucketed by the day the session began.
    sqlx::query(
        "insert into usage_daily (owner_id, day, metric, quantity) \
         select v.owner_id, $1, 'watch_seconds', round(sum(e.value) / 1000.0)::bigint \
         from playback_events e join videos v on v.id = e.video_id \
         where e.session_day = $1 and e.kind = 'watch_time' \
         group by v.owner_id having round(sum(e.value) / 1000.0) > 0",
    )
    .bind(day)
    .execute(&mut *tx)
    .await?;
    // What was kept at the end of the day. `upload_reserved_bytes` is what a recording still being made has taken.
    sqlx::query(
        "insert into usage_daily (owner_id, day, metric, quantity) \
         select owner_id, $1, m.metric, m.quantity from ( \
            select owner_id, \
                   sum(greatest(size_bytes, upload_reserved_bytes))::bigint as bytes, count(*)::bigint as videos \
            from videos \
            where created_at < (($1::date + 1)::timestamp at time zone 'UTC') \
              and (deleted_at is null or deleted_at >= (($1::date + 1)::timestamp at time zone 'UTC')) \
              and status <> 'failed' \
            group by owner_id) k \
         cross join lateral (values ('storage_bytes', k.bytes), ('videos', k.videos)) as m(metric, quantity) \
         where m.quantity > 0",
    )
    .bind(day)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "insert into usage_daily (owner_id, day, metric, quantity) \
         select v.owner_id, $1, 'transcode_media_seconds', sum(v.duration_seconds)::bigint \
         from jobs j \
         join videos v on j.payload ->> 'video_id' ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
                      and v.id = (j.payload ->> 'video_id')::uuid \
         where j.kind in ('transcode', 'transcode_rest') \
           and j.completed_at >= ($1::date)::timestamp at time zone 'UTC' \
           and j.completed_at < (($1::date + 1)::timestamp at time zone 'UTC') \
           and v.duration_seconds > 0 \
         group by v.owner_id",
    )
    .bind(day)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}
