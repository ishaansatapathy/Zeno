pub mod accounts;
pub mod operations;
pub mod routes;

use axum::http::StatusCode;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::{ApiError, FieldError};

pub(super) fn missing() -> ApiError {
    ApiError::Http {
        status: StatusCode::NOT_FOUND,
        code: "not_found",
        message: "Resource not found.".into(),
    }
}

pub(super) fn conflict(message: &'static str) -> ApiError {
    ApiError::Http {
        status: StatusCode::CONFLICT,
        code: "invalid_state",
        message: message.into(),
    }
}

pub(super) fn reason(raw: &str) -> Result<&str, ApiError> {
    let value = raw.trim();
    if value.is_empty() || value.chars().count() > 300 || value.chars().any(char::is_control) {
        return Err(ApiError::validation(vec![FieldError::new(
            "reason",
            "Enter 1 to 300 printable characters.",
        )]));
    }
    Ok(value)
}

pub(super) async fn audit(
    db: &mut PgConnection,
    actor: Uuid,
    action: &str,
    target: &str,
    reason: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("insert into admin_audit(actor_id,action,target,reason) values ($1,$2,$3,$4)")
        .bind(actor)
        .bind(action)
        .bind(target)
        .bind(reason)
        .execute(db)
        .await?;
    Ok(())
}
