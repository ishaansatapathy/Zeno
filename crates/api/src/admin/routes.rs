use axum::extract::{rejection::QueryRejection, Path, Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::Response;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;
use zeno_core::model::Role;

use crate::auth::extractor::{ApiJson, AuthUser};
use crate::cursor::TimeCursor;
use crate::error::{ApiError, ErrorBody, FieldError};
use crate::ratelimit::{enforce_user, policies};
use crate::state::AppState;

use super::accounts::{
    self, AccountAction, AccountActionRequest, AccountActionResult, AccountView, AdminAccount,
    AdminDirectory,
};
use super::operations::{
    self, ConsoleOrderDetail, ConsolePage, ConsolePayload, ConsoleSection, FlagRequest,
    PayloadRequest, PaymentRequest,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/v1/admin/users", get(directory))
        .route("/v1/admin/users/:id", get(account))
        .route("/v1/admin/users/:id/action", post(account_action))
        .route("/v1/admin/account-views/:id", get(account_view))
        .route("/v1/admin/account-views/:id/close", post(close_view))
        .route("/v1/admin/operations", get(operations_page))
        .route("/v1/admin/orders/:id", get(order))
        .route("/v1/admin/orders/:id/payload", post(raw_payload))
        .route("/v1/admin/videos/:id/takedown", post(take_down))
        .route("/v1/admin/creators/:id/payments", post(record_payment))
        .route("/v1/admin/jobs/:id/retry", post(retry))
        .route("/v1/admin/flags/:key", patch(flag))
        .layer(middleware::map_response(private))
}

async fn private(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

async fn staff(
    state: &AppState,
    user: &AuthUser,
    admin_only: bool,
    write: bool,
) -> Result<(), ApiError> {
    let roles: &[Role] = if admin_only {
        &[Role::Admin]
    } else {
        &[Role::Admin, Role::Support]
    };
    user.require_role(roles)?;
    let policy = if write {
        &policies::ADMIN_WRITE
    } else {
        &policies::ADMIN_READ
    };
    enforce_user(state, policy, user.id).await
}

fn uuid(raw: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw).map_err(|_| super::missing())
}

fn query<T>(input: Result<Query<T>, QueryRejection>) -> Result<T, ApiError> {
    input.map(|Query(value)| value).map_err(|_| {
        ApiError::validation(vec![FieldError::new(
            "query",
            "Check the query parameters.",
        )])
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DirectoryQuery {
    q: Option<String>,
    cursor: Option<String>,
}

#[utoipa::path(get,path="/v1/admin/users",tag="admin",security(("session"=[])),
    params(("q"=Option<String>,Query),("cursor"=Option<String>,Query)),
    responses((status=200,body=AdminDirectory),(status=400,body=ErrorBody),(status=401,body=ErrorBody),
              (status=403,body=ErrorBody),(status=422,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn directory(
    State(s): State<AppState>,
    u: AuthUser,
    input: Result<Query<DirectoryQuery>, QueryRejection>,
) -> Result<Json<AdminDirectory>, ApiError> {
    staff(&s, &u, false, false).await?;
    let input = query(input)?;
    let after = input
        .cursor
        .as_deref()
        .map(TimeCursor::decode)
        .transpose()?;
    Ok(Json(accounts::directory(&s.db, input.q, after).await?))
}

#[utoipa::path(get,path="/v1/admin/users/{id}",tag="admin",security(("session"=[])),params(("id"=Uuid,Path)),
    responses((status=200,body=AdminAccount),(status=401,body=ErrorBody),(status=403,body=ErrorBody),
              (status=404,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn account(
    State(s): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<AdminAccount>, ApiError> {
    staff(&s, &u, false, false).await?;
    Ok(Json(
        accounts::account(&s.db, uuid(&id)?, u.role == Role::Admin).await?,
    ))
}

#[utoipa::path(post,path="/v1/admin/users/{id}/action",tag="admin",security(("session"=[])),params(("id"=Uuid,Path)),request_body=AccountActionRequest,
    responses((status=200,body=AccountActionResult),(status=401,body=ErrorBody),(status=403,body=ErrorBody),
              (status=404,body=ErrorBody),(status=409,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn account_action(
    State(s): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<AccountActionRequest>,
) -> Result<Json<AccountActionResult>, ApiError> {
    staff(&s, &u, body.action != AccountAction::OpenView, true).await?;
    Ok(Json(accounts::action(&s, &u, uuid(&id)?, body).await?))
}

#[utoipa::path(get,path="/v1/admin/account-views/{id}",tag="admin",security(("session"=[])),params(("id"=Uuid,Path)),
    responses((status=200,body=AccountView),(status=401,body=ErrorBody),(status=403,body=ErrorBody),
              (status=404,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn account_view(
    State(s): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<AccountView>, ApiError> {
    staff(&s, &u, false, false).await?;
    Ok(Json(accounts::view(&s.db, &u, uuid(&id)?).await?))
}

#[utoipa::path(post,path="/v1/admin/account-views/{id}/close",tag="admin",security(("session"=[])),params(("id"=Uuid,Path)),
    responses((status=204,description="Read-only view ended"),(status=401,body=ErrorBody),(status=403,body=ErrorBody),
              (status=404,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn close_view(
    State(s): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    staff(&s, &u, false, true).await?;
    accounts::close_view(&s.db, &u, uuid(&id)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OperationsQuery {
    section: ConsoleSection,
    offset: Option<u32>,
}

#[utoipa::path(get,path="/v1/admin/operations",tag="admin",security(("session"=[])),
    params(("section"=ConsoleSection,Query),("offset"=Option<u32>,Query)),
    responses((status=200,body=ConsolePage),(status=401,body=ErrorBody),(status=403,body=ErrorBody),
              (status=422,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn operations_page(
    State(s): State<AppState>,
    u: AuthUser,
    input: Result<Query<OperationsQuery>, QueryRejection>,
) -> Result<Json<ConsolePage>, ApiError> {
    staff(&s, &u, false, false).await?;
    let input = query(input)?;
    Ok(Json(
        operations::list(&s.db, &u, input.section, input.offset.unwrap_or_default()).await?,
    ))
}

#[utoipa::path(get,path="/v1/admin/orders/{id}",tag="admin",security(("session"=[])),params(("id"=Uuid,Path)),
    responses((status=200,body=ConsoleOrderDetail),(status=401,body=ErrorBody),(status=403,body=ErrorBody),
              (status=404,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn order(
    State(s): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<ConsoleOrderDetail>, ApiError> {
    staff(&s, &u, false, false).await?;
    Ok(Json(operations::order(&s.db, uuid(&id)?).await?))
}

#[utoipa::path(post,path="/v1/admin/orders/{id}/payload",tag="admin",security(("session"=[])),
    params(("id"=Uuid,Path)),request_body=PayloadRequest,
    responses((status=200,body=ConsolePayload),(status=401,body=ErrorBody),(status=403,body=ErrorBody),
              (status=404,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn raw_payload(
    State(s): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<PayloadRequest>,
) -> Result<Json<ConsolePayload>, ApiError> {
    staff(&s, &u, true, true).await?;
    Ok(Json(
        operations::payload(&s.db, u.id, uuid(&id)?, body).await?,
    ))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AdminReason {
    reason: String,
}

#[utoipa::path(post,path="/v1/admin/videos/{id}/takedown",tag="admin",security(("session"=[])),
    params(("id"=Uuid,Path)),request_body=AdminReason,
    responses((status=204,description="Video removed from playback"),(status=401,body=ErrorBody),
              (status=403,body=ErrorBody),(status=404,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn take_down(
    State(s): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<AdminReason>,
) -> Result<StatusCode, ApiError> {
    staff(&s, &u, true, true).await?;
    operations::take_down(&s.db, u.id, uuid(&id)?, &body.reason).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post,path="/v1/admin/creators/{id}/payments",tag="admin",security(("session"=[])),
    params(("id"=Uuid,Path)),request_body=PaymentRequest,
    responses((status=204,description="Payment recorded; the creator is active on the plan until the date it covers"),
              (status=401,body=ErrorBody),(status=403,body=ErrorBody),(status=404,body=ErrorBody),
              (status=409,description="`payment_already_recorded`",body=ErrorBody),(status=422,body=ErrorBody),
              (status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn record_payment(
    State(s): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<PaymentRequest>,
) -> Result<StatusCode, ApiError> {
    staff(&s, &u, true, true).await?;
    operations::record_payment(&s.db, u.id, uuid(&id)?, body).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post,path="/v1/admin/jobs/{id}/retry",tag="admin",security(("session"=[])),
    params(("id"=Uuid,Path)),request_body=AdminReason,
    responses((status=204,description="Transcode queued"),(status=401,body=ErrorBody),(status=403,body=ErrorBody),
              (status=404,body=ErrorBody),(status=409,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn retry(
    State(s): State<AppState>,
    u: AuthUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<AdminReason>,
) -> Result<StatusCode, ApiError> {
    staff(&s, &u, true, true).await?;
    let retention_days = i32::try_from(s.config.source_retention_days).unwrap_or(i32::MAX);
    operations::retry(&s.db, u.id, uuid(&id)?, &body.reason, retention_days).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(patch,path="/v1/admin/flags/{key}",tag="admin",security(("session"=[])),
    params(("key"=String,Path)),request_body=FlagRequest,
    responses((status=204,description="Feature flag saved"),(status=401,body=ErrorBody),(status=403,body=ErrorBody),
              (status=409,body=ErrorBody),(status=429,body=ErrorBody),(status=503,body=ErrorBody)))]
pub(crate) async fn flag(
    State(s): State<AppState>,
    u: AuthUser,
    Path(key): Path<String>,
    ApiJson(body): ApiJson<FlagRequest>,
) -> Result<StatusCode, ApiError> {
    staff(&s, &u, true, true).await?;
    operations::flag(&s.db, u.id, &key, body).await?;
    Ok(StatusCode::NO_CONTENT)
}
