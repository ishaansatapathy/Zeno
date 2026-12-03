use std::time::Duration;

use axum::extract::State;
use axum::http::{header, HeaderName, StatusCode};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use ring::hmac;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use utoipa::ToSchema;

use crate::auth::extractor::{ApiJson, AuthUser, Client};
use crate::error::{ApiError, ErrorBody};
use crate::privacy::erasure::{self, DeletionStatus};
use crate::privacy::exports::{self, ExportStatus};
use crate::ratelimit::{self, policies};
use crate::secret::Secret;
use crate::state::AppState;

pub const PRIVACY_VERSION: &str = "1";
pub const TERMS_VERSION: &str = "1";
const PRIVACY_NOTICE: &str = concat!(
    "Zeno uses your account and contact details to provide your account, content and purchases. ",
    "Session and playback information supports playback, learning progress, security and service measurement. ",
    "If you request an export, it is kept for up to seven days. ",
    "Service messages such as receipts and security notices are part of providing your account. ",
    "Marketing email preferences are recorded separately."
);
const TERMS_NOTICE: &str = concat!(
    "Use Zeno only for content you are permitted to upload or share. ",
    "Keep your sign-in credentials private and respect other people's access to their content."
);
type PrivateJson<T> = ([(HeaderName, &'static str); 1], Json<T>);

fn private_json<T>(body: T) -> PrivateJson<T> {
    ([(header::CACHE_CONTROL, "private, no-store")], Json(body))
}

pub(super) fn conflict(code: &'static str, message: &str) -> ApiError {
    ApiError::Http {
        status: StatusCode::CONFLICT,
        code,
        message: message.into(),
    }
}

pub fn me_router() -> Router<AppState> {
    Router::new()
        .route("/", delete(request_deletion))
        .route("/deletion", get(deletion_status).delete(cancel_deletion))
        .route("/deletion/confirm", post(confirm_deletion))
        .route("/consents", get(consents).put(save_consents))
        .route("/export", get(export_status).post(request_export))
        .route("/export/download", get(download_export))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletionRequest {
    #[schema(value_type = String, format = Password)]
    password: Secret,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DeletionConfirmation {
    #[schema(value_type = String, format = Password)]
    token: Secret,
}

#[utoipa::path(
    delete, path = "/v1/me", tag = "privacy", security(("session" = [])),
    request_body = DeletionRequest,
    responses(
        (status = 202, description = "One-hour confirmation sent to the verified email."),
        (status = 403, description = "The password was refused.", body = ErrorBody),
        (status = 409, description = "An obligation, hold or existing schedule prevents the request.", body = ErrorBody)
    )
)]
pub async fn request_deletion(
    State(state): State<AppState>,
    user: AuthUser,
    ApiJson(body): ApiJson<DeletionRequest>,
) -> Result<StatusCode, ApiError> {
    ratelimit::enforce_user(&state, &policies::PRIVACY_ERASURE, user.id).await?;
    erasure::request(&state, user.id, body.password).await?;
    Ok(StatusCode::ACCEPTED)
}

#[utoipa::path(
    get, path = "/v1/me/deletion", tag = "privacy", security(("session" = [])),
    responses((status = 200, description = "Confirmation state, deadline and any outstanding blocker.", body = DeletionStatus))
)]
pub async fn deletion_status(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<PrivateJson<DeletionStatus>, ApiError> {
    Ok(private_json(erasure::status(&state.db, user.id).await?))
}

#[utoipa::path(
    post, path = "/v1/me/deletion/confirm", tag = "privacy", security(("session" = [])),
    request_body = DeletionConfirmation,
    responses(
        (status = 200, description = "Scheduled after a fourteen-day grace period.", body = DeletionStatus),
        (status = 400, description = "Confirmation token was invalid, expired or already used.", body = ErrorBody),
        (status = 409, description = "An obligation or hold prevents scheduling.", body = ErrorBody)
    )
)]
pub async fn confirm_deletion(
    State(state): State<AppState>,
    user: AuthUser,
    ApiJson(body): ApiJson<DeletionConfirmation>,
) -> Result<PrivateJson<DeletionStatus>, ApiError> {
    ratelimit::enforce_user(&state, &policies::PRIVACY_ERASURE, user.id).await?;
    Ok(private_json(
        erasure::confirm(&state, user.id, body.token).await?,
    ))
}

#[utoipa::path(
    delete, path = "/v1/me/deletion", tag = "privacy", security(("session" = [])),
    responses(
        (status = 204, description = "Any cancellable request was removed."),
        (status = 409, description = "The cancellation period has ended.", body = ErrorBody)
    )
)]
pub async fn cancel_deletion(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<StatusCode, ApiError> {
    erasure::cancel(&state, user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema, FromRow)]
pub struct ConsentRecord {
    privacy_version: String,
    terms_version: String,
    analytics: bool,
    marketing_email: bool,
    recorded_at: DateTime<Utc>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ConsentRequest {
    privacy_version: String,
    terms_version: String,
    analytics: bool,
    marketing_email: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ConsentStatus {
    privacy_version: &'static str,
    terms_version: &'static str,
    privacy_notice: &'static str,
    terms_notice: &'static str,
    current: Option<ConsentRecord>,
}

fn consent_status(current: Option<ConsentRecord>) -> ConsentStatus {
    ConsentStatus {
        privacy_version: PRIVACY_VERSION,
        terms_version: TERMS_VERSION,
        privacy_notice: PRIVACY_NOTICE,
        terms_notice: TERMS_NOTICE,
        current,
    }
}

const LATEST_CONSENT: &str =
    "select privacy_version,terms_version,analytics,marketing_email,recorded_at
     from consents where user_id=$1 order by id desc limit 1";

#[utoipa::path(
    get, path = "/v1/me/consents", tag = "privacy", security(("session" = [])),
    responses(
        (status = 200, description = "The current notice versions and account choices.", body = ConsentStatus),
        (status = 401, description = "Sign in to see account choices.", body = ErrorBody)
    )
)]
pub async fn consents(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<PrivateJson<ConsentStatus>, ApiError> {
    let row = sqlx::query_as(LATEST_CONSENT)
        .bind(user.id)
        .fetch_optional(&state.db)
        .await?;
    Ok(private_json(consent_status(row)))
}

#[utoipa::path(
    put, path = "/v1/me/consents", tag = "privacy", security(("session" = [])),
    request_body = ConsentRequest,
    responses(
        (status = 200, description = "The new choices have been recorded.", body = ConsentStatus),
        (status = 401, description = "Sign in to set account choices.", body = ErrorBody),
        (status = 409, description = "`notice_changed`: reload and review the current versions.", body = ErrorBody)
    )
)]
pub async fn save_consents(
    State(state): State<AppState>,
    user: AuthUser,
    Client(client): Client,
    ApiJson(body): ApiJson<ConsentRequest>,
) -> Result<PrivateJson<ConsentStatus>, ApiError> {
    if body.privacy_version != PRIVACY_VERSION || body.terms_version != TERMS_VERSION {
        return Err(conflict(
            "notice_changed",
            "Review the current privacy notice and terms before saving.",
        ));
    }
    ratelimit::enforce_user(&state, &policies::CONSENT_WRITE, user.id).await?;
    let mut tx = state.db.begin().await?;
    sqlx::query("select id from users where id=$1 for no key update")
        .bind(user.id)
        .fetch_one(&mut *tx)
        .await?;
    let current: Option<ConsentRecord> = sqlx::query_as(LATEST_CONSENT)
        .bind(user.id)
        .fetch_optional(&mut *tx)
        .await?;
    if current.as_ref().is_some_and(|row| {
        row.privacy_version == PRIVACY_VERSION
            && row.terms_version == TERMS_VERSION
            && row.analytics == body.analytics
            && row.marketing_email == body.marketing_email
    }) {
        tx.commit().await?;
        return Ok(private_json(consent_status(current)));
    }
    let hash = client.ip.map(|ip| {
        let key = hmac::Key::new(hmac::HMAC_SHA256, state.config.share_view_secret.as_bytes());
        hmac::sign(&key, format!("consent-ip:v1:{}:{ip}", user.id).as_bytes())
            .as_ref()
            .to_vec()
    });
    let row = sqlx::query_as(
        "insert into consents(user_id,privacy_version,terms_version,analytics,marketing_email,ip_hash)
         values($1,$2,$3,$4,$5,$6) returning privacy_version,terms_version,analytics,marketing_email,recorded_at",
    ).bind(user.id).bind(PRIVACY_VERSION).bind(TERMS_VERSION).bind(body.analytics)
        .bind(body.marketing_email).bind(hash).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(private_json(consent_status(Some(row))))
}

#[derive(Serialize, ToSchema)]
pub struct ExportEnvelope {
    export: Option<ExportStatus>,
}

#[derive(Serialize, ToSchema)]
pub struct ExportDownload {
    download_url: String,
    expires_in_seconds: u64,
}

#[utoipa::path(
    get, path = "/v1/me/export", tag = "privacy", security(("session" = [])),
    responses(
        (status = 200, description = "The caller's active export, if any.", body = ExportEnvelope),
        (status = 401, description = "Sign in to see personal exports.", body = ErrorBody)
    )
)]
pub async fn export_status(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<PrivateJson<ExportEnvelope>, ApiError> {
    let export = exports::current(&state.db, user.id)
        .await?
        .map(ExportStatus::from);
    Ok(private_json(ExportEnvelope { export }))
}

#[utoipa::path(
    post, path = "/v1/me/export", tag = "privacy", security(("session" = [])),
    responses(
        (status = 202, description = "The export request was accepted, or an active export is already available.", body = ExportStatus),
        (status = 401, description = "Sign in to request an export.", body = ErrorBody),
        (status = 409, description = "The previous archive is expiring. Retry after cleanup.", body = ErrorBody)
    )
)]
pub async fn request_export(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<(StatusCode, PrivateJson<ExportStatus>), ApiError> {
    ratelimit::enforce_user(&state, &policies::PRIVACY_EXPORT, user.id).await?;
    let row = exports::request(&state.db, user.id).await?.ok_or_else(|| {
        conflict(
            "export_cleanup_pending",
            "Your previous export is expiring. Try again shortly.",
        )
    })?;
    Ok((StatusCode::ACCEPTED, private_json(row.into())))
}

#[utoipa::path(
    get, path = "/v1/me/export/download", tag = "privacy", security(("session" = [])),
    responses(
        (status = 200, description = "A short-lived download URL for the caller's export.", body = ExportDownload),
        (status = 401, description = "Sign in to download your export.", body = ErrorBody),
        (status = 404, description = "No downloadable export is available.", body = ErrorBody)
    )
)]
pub async fn download_export(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<PrivateJson<ExportDownload>, ApiError> {
    let not_found = || ApiError::Http {
        status: StatusCode::NOT_FOUND,
        code: "export_not_ready",
        message: "No downloadable export is available.".into(),
    };
    let row = exports::current(&state.db, user.id)
        .await?
        .filter(|row| row.ready_at.is_some())
        .ok_or_else(not_found)?;
    let remaining = u64::try_from((row.expires_at - Utc::now()).num_seconds()).unwrap_or(0);
    let expires_in_seconds = remaining.min(exports::DOWNLOAD_SECONDS);
    if expires_in_seconds == 0 {
        return Err(not_found());
    }
    let download_url = state
        .store
        .presign_get(
            &exports::key(row.id),
            Duration::from_secs(expires_in_seconds),
        )
        .into();
    Ok(private_json(ExportDownload {
        download_url,
        expires_in_seconds,
    }))
}
