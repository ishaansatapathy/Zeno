use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{Datelike, Utc};
use serde::Deserialize;
use zeno_core::bitrate;

use crate::auth::extractor::AuthUser;
use crate::error::{ApiError, ErrorBody, FieldError};
use crate::plans::service as plans;
use crate::quota;
use crate::ratelimit::{self, policies};
use crate::state::AppState;
use crate::usage::dto::{
    DeliveryEstimate, UsageAlert, UsageDay, UsageEnvelope, UsageResponse, WatchUsage,
};
use crate::usage::report;

/// Mounted under `/v1/me`.
pub fn me_router() -> Router<AppState> {
    Router::new().route("/usage", get(show))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MonthQuery {
    month: Option<String>,
}

fn invalid(message: &'static str) -> ApiError {
    ApiError::validation(vec![FieldError::new("month", message)])
}

/// What the signed-in creator used in a month: watched time, what they keep, encoding, by day, with a projection for the
/// month still going and an alert for each limit at 80% or more.
///
/// The figures by day are rebuilt every hour from the raw records (`as_of` says when), so today's are partial. Days and
/// months are UTC. Watching is counted on the day a viewing began.
#[utoipa::path(
    get,
    path = "/v1/me/usage",
    operation_id = "usage_show",
    tag = "account",
    params(("month" = Option<String>, Query, description = "`YYYY-MM`; this month when absent.")),
    responses(
        (status = 200, description = "The month's usage.", body = UsageEnvelope),
        (status = 401, description = "`unauthenticated`", body = ErrorBody),
        (status = 422, description = "`validation_failed`: not a month.", body = ErrorBody),
        (status = 429, description = "`too_many_requests`", body = ErrorBody, headers(("Retry-After" = u64, description = "Seconds until the budget is available again."))),
    ),
    security(("session" = []))
)]
pub(crate) async fn show(
    State(state): State<AppState>,
    user: AuthUser,
    query: Result<Query<MonthQuery>, QueryRejection>,
) -> Result<Json<UsageEnvelope>, ApiError> {
    ratelimit::enforce_user(&state, &policies::STORAGE_READ, user.id).await?;
    let Query(query) = query.map_err(|_| invalid("Use month=YYYY-MM."))?;
    let today = Utc::now().date_naive();
    let label = query
        .month
        .unwrap_or_else(|| format!("{:04}-{:02}", today.year(), today.month()));
    let (first, next) =
        report::parse_month(&label).ok_or_else(|| invalid("Use YYYY-MM, for example 2026-12."))?;

    let month = report::month(&state.db, user.id, first, next).await?;
    let plan = plans::current(&state.db, user.id).await?;
    let kept = quota::service::usage(&state, user.id).await?;

    let mut alerts = Vec::new();
    alerts.extend(report::alert(
        "storage_bytes",
        kept.used_bytes,
        kept.quota_bytes,
    ));
    if let Some(max) = plan.limits.videos {
        alerts.extend(report::alert("videos", kept.videos, max));
    }
    if let Some(max) = plan.limits.watch_seconds_monthly {
        alerts.extend(report::alert("watch_seconds", month.watch_seconds, max));
    }

    Ok(Json(UsageEnvelope {
        usage: UsageResponse {
            month: label,
            as_of: month.as_of,
            watch: WatchUsage {
                total_seconds: month.watch_seconds,
                projected_seconds: report::projection(month.watch_seconds, first, next, today),
                delivery_estimate: DeliveryEstimate {
                    at_lowest_quality_bytes: bitrate::bytes_at(
                        month.watch_seconds,
                        bitrate::LOWEST_RENDITION_KBPS,
                    ),
                    at_highest_quality_bytes: bitrate::bytes_at(
                        month.watch_seconds,
                        bitrate::HIGHEST_RENDITION_KBPS,
                    ),
                },
            },
            transcode_media_seconds: month.transcode_media_seconds,
            storage_bytes_latest: month.storage_bytes_latest,
            storage_bytes_peak: month.storage_bytes_peak,
            videos_latest: month.videos_latest,
            daily: month
                .daily
                .into_iter()
                .map(|d| UsageDay {
                    day: d.day,
                    watch_seconds: d.watch_seconds,
                    storage_bytes: d.storage_bytes,
                    videos: d.videos,
                    transcode_media_seconds: d.transcode_media_seconds,
                })
                .collect(),
            alerts: alerts
                .into_iter()
                .map(|a| UsageAlert {
                    metric: a.metric.to_owned(),
                    level: a.level.to_owned(),
                    used: a.used,
                    limit: a.limit,
                    percent: a.percent,
                })
                .collect(),
        },
    }))
}
