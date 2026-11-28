use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgPool, Postgres, Transaction};
use utoipa::ToSchema;
use uuid::Uuid;

use super::refresh::TIME_ZONE;
use super::routes::DateRange;

const BUCKETS: usize = 100;
const MIN_COHORT: i64 = 5;

#[derive(Serialize, ToSchema, Default)]
pub struct AnalyticsTotals {
    views: i64,
    unique_viewers: i64,
    watch_seconds: i64,
    completions: i64,
    revenue_paise: i64,
    refunded_paise: i64,
    net_revenue_paise: i64,
    enrollments: i64,
    refunds: i64,
}

#[derive(Serialize, ToSchema, FromRow)]
pub struct FinanceDay {
    day: NaiveDate,
    revenue_paise: i64,
    refunded_paise: i64,
    enrollments: i64,
    refunds: i64,
}

#[derive(Serialize, ToSchema)]
pub struct RetentionDropoff {
    bucket: usize,
    time_seconds: Option<i32>,
    viewers_lost: i64,
}

#[derive(FromRow)]
struct LessonRow {
    lesson_id: Uuid,
    title: String,
    deleted: bool,
    duration_seconds: Option<i32>,
    views: i64,
    unique_viewers: i64,
    watch_seconds: i64,
    completions: i64,
}

#[derive(Serialize, ToSchema)]
pub struct LessonAnalytics {
    lesson_id: Uuid,
    title: String,
    deleted: bool,
    duration_seconds: Option<i32>,
    views: i64,
    unique_viewers: i64,
    watch_seconds: i64,
    completions: i64,
    /// Distinct viewers observed in each of 100 consecutive one-percent buckets.
    retention: Vec<i64>,
    top_dropoffs: Vec<RetentionDropoff>,
}

impl LessonAnalytics {
    fn build(row: LessonRow, retention: [i64; BUCKETS]) -> Self {
        let mut top_dropoffs: Vec<_> = retention
            .windows(2)
            .enumerate()
            .filter(|(_, counts)| counts[0] > counts[1])
            .map(|(index, counts)| {
                let bucket = index + 1;
                RetentionDropoff {
                    bucket,
                    time_seconds: row.duration_seconds.map(|duration| {
                        (i64::from(duration) * bucket as i64 / BUCKETS as i64) as i32
                    }),
                    viewers_lost: counts[0] - counts[1],
                }
            })
            .collect();
        top_dropoffs.sort_unstable_by_key(|dropoff| (-dropoff.viewers_lost, dropoff.bucket));
        top_dropoffs.truncate(3);
        Self {
            lesson_id: row.lesson_id,
            title: row.title,
            deleted: row.deleted,
            duration_seconds: row.duration_seconds,
            views: row.views,
            unique_viewers: row.unique_viewers,
            watch_seconds: row.watch_seconds,
            completions: row.completions,
            retention: retention.into(),
            top_dropoffs,
        }
    }
}

#[derive(Serialize, ToSchema)]
pub struct CourseAnalytics {
    course_id: Uuid,
    from: NaiveDate,
    to: NaiveDate,
    timezone: &'static str,
    currency: &'static str,
    refreshed_at: Option<DateTime<Utc>>,
    totals: AnalyticsTotals,
    daily: Vec<FinanceDay>,
    lessons: Vec<LessonAnalytics>,
}

#[derive(Serialize, ToSchema, FromRow)]
pub struct QualityMetrics {
    viewers: i64,
    sessions: i64,
    ttff_p50_ms: Option<f64>,
    ttff_p95_ms: Option<f64>,
    rebuffer_ratio: Option<f64>,
}

#[derive(Serialize, ToSchema)]
pub struct PlaybackQuality {
    from: NaiveDate,
    to: NaiveDate,
    timezone: &'static str,
    refreshed_at: Option<DateTime<Utc>>,
    suppressed: bool,
    metrics: Option<QualityMetrics>,
}

async fn snapshot(db: &PgPool) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("set transaction isolation level repeatable read read only")
        .execute(&mut *tx)
        .await?;
    sqlx::query("set local statement_timeout = '10s'")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

async fn refreshed_at(
    tx: &mut Transaction<'_, Postgres>,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar("select refreshed_at from analytics_refresh_state where singleton")
        .fetch_optional(&mut **tx)
        .await
}

pub(super) async fn course(
    db: &PgPool,
    id: Uuid,
    creator: Uuid,
    range: DateRange,
) -> Result<Option<CourseAnalytics>, sqlx::Error> {
    let mut tx = snapshot(db).await?;
    if crate::courses::repo::find_owned(&mut *tx, id, creator)
        .await?
        .is_none()
    {
        return Ok(None);
    }
    let refreshed_at = refreshed_at(&mut tx).await?;
    let daily: Vec<FinanceDay> = sqlx::query_as(FINANCE)
        .bind(id)
        .bind(range.from)
        .bind(range.to)
        .fetch_all(&mut *tx)
        .await?;
    let rows: Vec<LessonRow> = sqlx::query_as(LESSONS)
        .bind(id)
        .bind(range.from)
        .bind(range.to)
        .fetch_all(&mut *tx)
        .await?;
    let mut retention = HashMap::<Uuid, [i64; BUCKETS]>::new();
    let retained: Vec<(Uuid, i32, i64)> = sqlx::query_as(RETENTION)
        .bind(id)
        .bind(range.from)
        .bind(range.to)
        .fetch_all(&mut *tx)
        .await?;
    for (lesson_id, bucket, count) in retained {
        retention.entry(lesson_id).or_insert([0; BUCKETS])[bucket as usize] = count;
    }
    let unique_viewers = sqlx::query_scalar(
        "select count(distinct a.viewer_key) from lesson_audience_daily a
         join lessons l on l.id=a.lesson_id where l.course_id=$1 and a.day between $2 and $3",
    )
    .bind(id)
    .bind(range.from)
    .bind(range.to)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    let mut totals = AnalyticsTotals {
        unique_viewers,
        ..Default::default()
    };
    for day in &daily {
        totals.revenue_paise += day.revenue_paise;
        totals.refunded_paise += day.refunded_paise;
        totals.enrollments += day.enrollments;
        totals.refunds += day.refunds;
    }
    totals.net_revenue_paise = totals.revenue_paise - totals.refunded_paise;
    let lessons = rows
        .into_iter()
        .map(|row| {
            totals.views += row.views;
            totals.watch_seconds += row.watch_seconds;
            totals.completions += row.completions;
            let coverage = retention.remove(&row.lesson_id).unwrap_or([0; BUCKETS]);
            LessonAnalytics::build(row, coverage)
        })
        .collect();
    Ok(Some(CourseAnalytics {
        course_id: id,
        from: range.from,
        to: range.to,
        timezone: TIME_ZONE,
        currency: "INR",
        refreshed_at,
        totals,
        daily,
        lessons,
    }))
}

pub(super) async fn quality(db: &PgPool, range: DateRange) -> Result<PlaybackQuality, sqlx::Error> {
    let mut tx = snapshot(db).await?;
    let refreshed_at = refreshed_at(&mut tx).await?;
    let metrics: QualityMetrics = sqlx::query_as(QUALITY)
        .bind(range.from)
        .bind(range.to)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    let suppressed = metrics.viewers < MIN_COHORT;
    Ok(PlaybackQuality {
        from: range.from,
        to: range.to,
        timezone: TIME_ZONE,
        refreshed_at,
        suppressed,
        metrics: (!suppressed).then_some(metrics),
    })
}

const FINANCE: &str = "
    select d.day,coalesce(s.revenue_paise,0) as revenue_paise,
           coalesce(s.refunded_paise,0) as refunded_paise,
           coalesce(s.enrollments,0) as enrollments,coalesce(s.refunds,0) as refunds
    from (select $2::date + n as day from generate_series(0,$3::date-$2::date) n) d
    left join course_stats_daily s on s.course_id=$1 and s.day=d.day order by d.day";

const LESSONS: &str = "
    select l.id as lesson_id,l.title,l.deleted_at is not null as deleted,v.duration_seconds,
           coalesce(s.views,0) as views,coalesce(a.unique_viewers,0) as unique_viewers,
           coalesce(s.watch_seconds,0) as watch_seconds,coalesce(s.completions,0) as completions
    from lessons l left join videos v on v.id=l.video_id
    left join lateral (
        select sum(views)::bigint as views,sum(watch_seconds)::bigint as watch_seconds,
               sum(completions)::bigint as completions
        from lesson_stats_daily where lesson_id=l.id and day between $2 and $3
    ) s on true
    left join lateral (
        select count(distinct viewer_key) as unique_viewers
        from lesson_audience_daily where lesson_id=l.id and day between $2 and $3
    ) a on true
    where l.course_id=$1 and (l.deleted_at is null or a.unique_viewers>0)
    order by l.deleted_at is not null,l.position,l.id";

const RETENTION: &str = "
    with coverage as (
        select a.lesson_id,a.viewer_key,bit_or(a.coverage) as watched
        from lesson_audience_daily a join lessons l on l.id=a.lesson_id
        where l.course_id=$1 and a.day between $2 and $3 and a.coverage<>B'0'::bit(100)
        group by a.lesson_id,a.viewer_key
    )
    select lesson_id,bucket,count(*)
    from coverage cross join generate_series(0,99) bucket
    where get_bit(watched,bucket)=1 group by lesson_id,bucket";

const QUALITY: &str = "
    with sessions as (
        select session_id,viewer_key,
               (array_agg(first_frame_ms order by day) filter (where first_frame_ms is not null))[1] as ttff,
               sum(rebuffer_ms) as rebuffer,sum(watch_ms) as watched
        from playback_qoe_daily where day between $1 and $2 group by session_id,viewer_key
    )
    select count(distinct viewer_key) as viewers,count(*) as sessions,
           percentile_cont(0.50) within group (order by ttff) as ttff_p50_ms,
           percentile_cont(0.95) within group (order by ttff) as ttff_p95_ms,
           (sum(rebuffer)/nullif(sum(rebuffer+watched),0))::double precision as rebuffer_ratio
    from sessions";
