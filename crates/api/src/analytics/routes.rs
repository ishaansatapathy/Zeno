use axum::extract::{rejection::QueryRejection, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use chrono::{Duration, NaiveDate, Utc};
use serde::Deserialize;
use uuid::Uuid;
use zeno_core::model::Role;

pub use super::report::{
    AnalyticsTotals, CourseAnalytics, FinanceDay, LessonAnalytics, PlaybackQuality, QualityMetrics,
    RetentionDropoff,
};
use super::{refresh::HISTORY_DAYS, report};
use crate::auth::extractor::AuthUser;
use crate::error::{ApiError, FieldError};
use crate::ratelimit::{self, policies};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/v1/analytics/courses/:id", get(course))
        .route("/v1/admin/analytics/playback", get(playback_quality))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Dates {
    from: Option<String>,
    to: Option<String>,
}

pub(super) struct DateRange {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

impl Dates {
    fn resolve(self, today: NaiveDate) -> Result<DateRange, ApiError> {
        let to = parse_date("to", self.to)?.unwrap_or(today);
        let oldest = today - Duration::days(HISTORY_DAYS - 1);
        let from = parse_date("from", self.from)?.unwrap_or((to - Duration::days(29)).max(oldest));
        if from < oldest || to > today || from > to {
            return Err(invalid(
                "from",
                "Use an ordered range within the last 90 IST days.",
            ));
        }
        Ok(DateRange { from, to })
    }
}

fn invalid(field: &'static str, message: &str) -> ApiError {
    ApiError::validation(vec![FieldError::new(field, message)])
}

fn parse_date(field: &'static str, value: Option<String>) -> Result<Option<NaiveDate>, ApiError> {
    value
        .map(|value| {
            NaiveDate::parse_from_str(&value, "%Y-%m-%d")
                .ok()
                .filter(|day| value.len() == 10 && day.format("%Y-%m-%d").to_string() == value)
                .ok_or_else(|| invalid(field, "Use YYYY-MM-DD."))
        })
        .transpose()
}

fn range(query: Result<Query<Dates>, QueryRejection>) -> Result<DateRange, ApiError> {
    let Query(dates) = query.map_err(|_| invalid("query", "Use one from date and one to date."))?;
    let today = (Utc::now() + Duration::minutes(330)).date_naive();
    dates.resolve(today)
}

#[utoipa::path(
    get, path = "/v1/analytics/courses/{id}", tag = "analytics", security(("session" = [])),
    params(("id" = Uuid, Path), ("from" = Option<String>, Query), ("to" = Option<String>, Query)),
    responses(
        (status = 200, description = "Owner's course analytics for inclusive IST dates", body = CourseAnalytics, headers(("Cache-Control" = String))),
        (status = 401, description = "Sign in required", body = crate::error::ErrorBody),
        (status = 403, description = "Creator access required", body = crate::error::ErrorBody),
        (status = 404, description = "Course unavailable", body = crate::error::ErrorBody),
        (status = 422, description = "Invalid date range", body = crate::error::ErrorBody),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorBody, headers(("Retry-After" = u64))),
        (status = 503, description = "Rate limiting unavailable", body = crate::error::ErrorBody)
    )
)]
pub(crate) async fn course(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    query: Result<Query<Dates>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    user.require_role(&[Role::Creator])?;
    ratelimit::enforce_user(&state, &policies::ANALYTICS_READ, user.id).await?;
    let id = Uuid::parse_str(&id).map_err(|_| missing_course())?;
    report::course(&state.db, id, user.id, range(query)?)
        .await?
        .map(private_report)
        .ok_or_else(missing_course)
}

fn missing_course() -> ApiError {
    ApiError::Http {
        status: StatusCode::NOT_FOUND,
        code: "not_found",
        message: "Course not found.".into(),
    }
}

#[utoipa::path(
    get, path = "/v1/admin/analytics/playback", tag = "analytics", security(("session" = [])),
    params(("from" = Option<String>, Query), ("to" = Option<String>, Query)),
    responses(
        (status = 200, description = "Aggregated playback quality for inclusive IST dates", body = PlaybackQuality, headers(("Cache-Control" = String))),
        (status = 401, description = "Sign in required", body = crate::error::ErrorBody),
        (status = 403, description = "Administrator access required", body = crate::error::ErrorBody),
        (status = 422, description = "Invalid date range", body = crate::error::ErrorBody),
        (status = 429, description = "Rate limit exceeded", body = crate::error::ErrorBody, headers(("Retry-After" = u64))),
        (status = 503, description = "Rate limiting unavailable", body = crate::error::ErrorBody)
    )
)]
pub(crate) async fn playback_quality(
    State(state): State<AppState>,
    user: AuthUser,
    query: Result<Query<Dates>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    user.require_role(&[Role::Admin])?;
    ratelimit::enforce_user(&state, &policies::ANALYTICS_READ, user.id).await?;
    Ok(private_report(
        report::quality(&state.db, range(query)?).await?,
    ))
}

fn private_report<T: serde::Serialize>(report: T) -> impl IntoResponse {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(report))
}
