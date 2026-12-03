use std::time::Duration;

use chrono::NaiveDate;
use sqlx::PgPool;

pub const HISTORY_DAYS: i64 = 90;
pub const TIME_ZONE: &str = "Asia/Kolkata";
const RECOMPUTE_DAYS: i64 = 3;

pub fn spawn_periodic(db: PgPool) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if let Err(error) = maintain_sample_partitions(&db).await {
                tracing::error!(%error, "analytics partition maintenance failed");
            }
            if let Err(error) = run_once(&db).await {
                tracing::error!(%error, "analytics rollup refresh failed");
            }
        }
    });
}

/// Replace the affected windows in one transaction. The watermark also catches up after downtime.
pub async fn run_once(db: &PgPool) -> Result<bool, sqlx::Error> {
    refresh(db, false).await
}

/// Rebuild all retained days from source data.
pub async fn rebuild(db: &PgPool) -> Result<bool, sqlx::Error> {
    refresh(db, true).await
}

async fn refresh(db: &PgPool, full: bool) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("set transaction isolation level repeatable read")
        .execute(&mut *tx)
        .await?;
    sqlx::query("set local statement_timeout = '120s'")
        .execute(&mut *tx)
        .await?;
    if !lock(&mut tx).await? {
        return Ok(false);
    }
    let today: NaiveDate = sqlx::query_scalar("select (now() at time zone 'Asia/Kolkata')::date")
        .fetch_one(&mut *tx)
        .await?;
    let oldest = today - chrono::Duration::days(HISTORY_DAYS - 1);
    let recent = today - chrono::Duration::days(RECOMPUTE_DAYS - 1);
    let previous: Option<NaiveDate> =
        sqlx::query_scalar("select through_day from analytics_refresh_state where singleton")
            .fetch_optional(&mut *tx)
            .await?;
    let from = match previous {
        // The last refresh could have been partway through its reported day.
        Some(day) if !full => recent.min(day).max(oldest),
        _ => oldest,
    };

    // The names are fixed. Retire old summaries and clear the interval to be recomputed.
    for table in [
        "lesson_audience_daily",
        "lesson_stats_daily",
        "course_stats_daily",
        "playback_qoe_daily",
    ] {
        sqlx::query(&format!(
            "delete from {table} where day < $1 or day between $2 and $3"
        ))
        .bind(oldest)
        .bind(from)
        .bind(today)
        .execute(&mut *tx)
        .await?;
    }
    for statement in [AUDIENCE, LESSONS, COURSES, QUALITY] {
        sqlx::query(statement)
            .bind(from)
            .bind(today)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query(
        "insert into analytics_refresh_state(singleton,through_day,refreshed_at) values (true,$1,clock_timestamp()) \
         on conflict(singleton) do update set through_day=excluded.through_day,refreshed_at=excluded.refreshed_at",
    ).bind(today).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(true)
}

pub(crate) async fn lock(db: &mut sqlx::PgConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select pg_try_advisory_xact_lock(6246639512037)")
        .fetch_one(db)
        .await
}

pub async fn maintain_sample_partitions(db: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("set local statement_timeout = '10s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "select maintain_lesson_sample_partitions((now() at time zone 'Asia/Kolkata')::date)",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

const AUDIENCE: &str = "
    insert into lesson_audience_daily(lesson_id,day,viewer_key,coverage,views,watch_seconds,completions)
    select lesson_id, (observed_at at time zone 'Asia/Kolkata')::date as day, viewer_key,
           bit_or(coverage), count(*) filter (where is_view), sum(watch_seconds),
           count(*) filter (where is_completion)
    from lesson_analytics_samples
    where observed_at >= ($1::date::timestamp at time zone 'Asia/Kolkata')
      and observed_at < (($2::date + 1)::timestamp at time zone 'Asia/Kolkata')
    group by lesson_id, day, viewer_key";

const LESSONS: &str = "
    insert into lesson_stats_daily(lesson_id,day,views,unique_viewers,watch_seconds,completions)
    select lesson_id,day,sum(views)::bigint,count(*),sum(watch_seconds)::bigint,sum(completions)::bigint
    from lesson_audience_daily where day between $1 and $2 group by lesson_id,day";

const COURSES: &str = "
    insert into course_stats_daily(course_id,day,revenue_paise,enrollments,refunds,refunded_paise)
    with bounds as (
        select ($1::date::timestamp at time zone 'Asia/Kolkata') as lo,
               (($2::date + 1)::timestamp at time zone 'Asia/Kolkata') as hi
    ), finance as (
        select o.course_id,(o.paid_at at time zone 'Asia/Kolkata')::date as day,
               sum(o.amount_paise)::bigint as revenue,0::bigint as enrolled,0::bigint as refunds,0::bigint as refunded
        from orders o cross join bounds b where o.paid_at >= b.lo and o.paid_at < b.hi
        group by o.course_id,day
        union all
        select course_id,(created_at at time zone 'Asia/Kolkata')::date,0,count(*),0,0
        from enrollments cross join bounds b where created_at >= b.lo and created_at < b.hi
        group by course_id,2
        union all
        select o.course_id,(r.completed_at at time zone 'Asia/Kolkata')::date,0,0,count(*),sum(r.amount_paise)::bigint
        from refunds r join orders o on o.id=r.order_id cross join bounds b
        where r.status='succeeded' and r.completed_at >= b.lo and r.completed_at < b.hi
          and exists (select 1 from ledger_journals j where j.kind='sale' and j.source_id=r.payment_id and j.order_id=o.id)
        group by o.course_id,2
    )
    select course_id,day,sum(revenue)::bigint,sum(enrolled)::bigint,sum(refunds)::bigint,sum(refunded)::bigint
    from finance group by course_id,day";

const QUALITY: &str = "
    insert into playback_qoe_daily(day,session_id,viewer_key,first_frame_ms,rebuffer_ms,watch_ms)
    with observations as (
        select e.session_id,(e.received_at at time zone 'Asia/Kolkata')::date as day,e.kind,e.value,e.seq,
               coalesce(e.qoe_viewer_key,
                 case when s.user_id is not null then sha256(convert_to('qoe-account:' || s.user_id::text,'UTF8'))
                      when s.id is not null then sha256(convert_to('qoe-session:' || s.id::text,'UTF8')) end) as viewer_key
        from playback_events e left join playback_sessions s on s.id=e.session_id
        where e.session_day between $1::date-2 and $2::date
          and e.received_at >= ($1::date::timestamp at time zone 'Asia/Kolkata')
          and e.received_at < (($2::date+1)::timestamp at time zone 'Asia/Kolkata')
          and e.kind in ('first_frame','rebuffer_end','watch_time')
    )
    select day,session_id,viewer_key,(array_agg(value order by seq) filter (where kind='first_frame'))[1],
           coalesce(sum(value) filter (where kind='rebuffer_end'),0),
           coalesce(sum(value) filter (where kind='watch_time'),0)
    from observations where viewer_key is not null group by day,session_id,viewer_key";
