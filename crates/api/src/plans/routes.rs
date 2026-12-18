use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};

use crate::auth::extractor::AuthUser;
use crate::error::{ApiError, ErrorBody};
use crate::plans::dto::{PlanEnvelope, PlanLimits, PlanResponse, PlanUsage};
use crate::plans::repo::GRACE_DAYS;
use crate::plans::service;
use crate::quota;
use crate::ratelimit::{self, policies};
use crate::state::AppState;
use crate::workspaces::service::MAX_PEOPLE;

/// Mounted under `/v1/me`.
pub fn me_router() -> Router<AppState> {
    Router::new().route("/plan", get(show))
}

/// The signed-in creator's plan, what it allows, and how much of that they use.
///
/// Limits stop new things only: someone over a limit (after moving to a smaller plan, say) keeps everything they
/// have and is told, when they try to add more, which limit it is. Uploads over the storage limit are refused with
/// `413 storage_quota_exceeded`, and a video over the plan's count with `403 video_limit_reached`.
#[utoipa::path(
    get,
    path = "/v1/me/plan",
    operation_id = "plan_show",
    tag = "account",
    responses(
        (status = 200, description = "The plan, its limits and the use so far.", body = PlanEnvelope),
        (status = 401, description = "`unauthenticated`", body = ErrorBody),
        (status = 429, description = "`too_many_requests`", body = ErrorBody, headers(("Retry-After" = u64, description = "Seconds until the budget is available again."))),
    ),
    security(("session" = []))
)]
pub(crate) async fn show(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<PlanEnvelope>, ApiError> {
    ratelimit::enforce_user(&state, &policies::STORAGE_READ, user.id).await?;
    let plan = service::current(&state.db, user.id).await?;
    let storage = quota::service::usage(&state, user.id).await?;
    // Only a paid period has a grace after it; a trial that ends is simply over.
    let restricts_at = match (plan.stage.as_deref(), plan.ends_at) {
        (Some("current" | "grace" | "restricted"), Some(ends)) => {
            Some(ends + chrono::Duration::days(i64::from(GRACE_DAYS)))
        }
        _ => None,
    };
    Ok(Json(PlanEnvelope {
        plan: PlanResponse {
            id: plan.id,
            name: plan.name,
            status: plan.status,
            ends_at: plan.ends_at,
            stage: plan.stage,
            restricts_at,
            limits: PlanLimits {
                storage_bytes: storage.quota_bytes,
                videos: plan.limits.videos,
                workspace_people: plan.limits.workspace_people.unwrap_or(MAX_PEOPLE),
                watch_seconds_monthly: plan.limits.watch_seconds_monthly,
            },
            usage: PlanUsage {
                storage_bytes: storage.used_bytes,
                videos: storage.videos,
            },
        },
    }))
}
