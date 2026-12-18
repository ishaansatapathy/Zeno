use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct UsageDay {
    /// A UTC day.
    #[schema(value_type = String, format = Date)]
    pub day: NaiveDate,
    pub watch_seconds: i64,
    pub storage_bytes: i64,
    pub videos: i64,
    pub transcode_media_seconds: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WatchUsage {
    /// Viewer-seconds on the creator's videos this month, from the days counted so far.
    pub total_seconds: i64,
    /// Where the month is heading at this pace; absent for a past month and for the first three days of this one.
    pub projected_seconds: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UsageAlert {
    /// `storage_bytes`, `videos` or `watch_seconds`.
    pub metric: String,
    /// `warning` from 80% of the limit, `limit` from 100%.
    pub level: String,
    pub used: i64,
    pub limit: i64,
    pub percent: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UsageResponse {
    /// `YYYY-MM`, a UTC month.
    pub month: String,
    /// When the numbers by day were last worked out (they are rebuilt every hour), if they have been.
    pub as_of: Option<DateTime<Utc>>,
    pub watch: WatchUsage,
    pub transcode_media_seconds: i64,
    /// What was kept at the end of the latest day with a figure, and the most it was this month.
    pub storage_bytes_latest: i64,
    pub storage_bytes_peak: i64,
    pub videos_latest: i64,
    pub daily: Vec<UsageDay>,
    /// Limits that are at 80% or more, from what is kept right now (not from the daily figures) and from the month's
    /// watched time against the plan's, if it has one. Nothing here stops anyone watching.
    pub alerts: Vec<UsageAlert>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UsageEnvelope {
    pub usage: UsageResponse,
}
