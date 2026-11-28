use axum::extract::{rejection::QueryRejection, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use uuid::Uuid;

use crate::auth::extractor::{ApiJson, AuthUser};
use crate::enrollments::dto::{
    EndSessionsResponse, EnrollmentCursor, EnrollmentEnvelope, EnrollmentResponse,
    ExtendAccessRequest, GrantRequest, GrantResponse, ListQuery, MyCourseResponse,
    MyCoursesEnvelope, RevokeQuery, StudentsEnvelope,
};
use crate::enrollments::roster::{self, ExportQuery, StudentQuery};
use crate::enrollments::service::{self, GrantResult};
use crate::error::{ApiError, ErrorBody, FieldError};
use crate::ratelimit::{enforce_user, policies};
use crate::state::AppState;

pub fn course_router() -> Router<AppState> {
    Router::new()
        .route("/:id/enroll", post(enroll))
        .route("/:id/grants", post(grant))
        .route("/:id/grants/:user", delete(revoke))
        .route("/:id/students", get(students))
        .route("/:id/students.csv", get(export_students))
        .route("/:id/students/:user", patch(extend))
        .route("/:id/students/:user/end-sessions", post(end_sessions))
}

pub fn me_router() -> Router<AppState> {
    Router::new().route("/courses", get(mine))
}

fn course_id(raw: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw).map_err(|_| ApiError::Http {
        status: StatusCode::NOT_FOUND,
        code: "not_found",
        message: "Course not found.".into(),
    })
}

async fn enroll(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<EnrollmentEnvelope>), ApiError> {
    crate::ratelimit::enforce_user(&state, &crate::ratelimit::policies::ENROLL, user.id).await?;
    let enrollment = service::enroll_free(&state, &user, course_id(&id)?).await?;
    Ok((
        StatusCode::CREATED,
        Json(EnrollmentEnvelope {
            enrollment: EnrollmentResponse::from(&enrollment),
        }),
    ))
}

async fn grant(
    State(state): State<AppState>,
    actor: AuthUser,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<GrantRequest>,
) -> Result<(StatusCode, Json<GrantResponse>), ApiError> {
    match service::grant(&state, &actor, course_id(&id)?, body.validate()?).await? {
        GrantResult::Enrolled(enrollment) => Ok((
            StatusCode::CREATED,
            Json(GrantResponse {
                status: "enrolled",
                enrollment: Some(EnrollmentResponse::from(&enrollment)),
                invited_email: None,
            }),
        )),
        GrantResult::Invited(email) => Ok((
            StatusCode::ACCEPTED,
            Json(GrantResponse {
                status: "invited",
                enrollment: None,
                invited_email: Some(email),
            }),
        )),
    }
}

#[utoipa::path(
    delete, path = "/v1/courses/{id}/grants/{user}", tag = "analytics", security(("session" = [])),
    params(("id" = Uuid, Path), ("user" = String, Path), ("reason" = Option<String>, Query)),
    responses((status = 204, description = "Access revoked"), (status = 401, body = ErrorBody),
              (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 422, body = ErrorBody), (status = 429, body = ErrorBody), (status = 503, body = ErrorBody))
)]
pub(crate) async fn revoke(
    State(state): State<AppState>,
    actor: AuthUser,
    Path((id, user)): Path<(String, String)>,
    query: Result<Query<RevokeQuery>, QueryRejection>,
) -> Result<StatusCode, ApiError> {
    enforce_user(&state, &policies::STUDENT_WRITE, actor.id).await?;
    let query = validated_query(query)?;
    service::revoke(&state, &actor, course_id(&id)?, &user, &query.validate()?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn mine(
    State(state): State<AppState>,
    user: AuthUser,
    Query(query): Query<ListQuery>,
) -> Result<Json<MyCoursesEnvelope>, ApiError> {
    let cursor = query
        .cursor
        .as_deref()
        .map(EnrollmentCursor::decode)
        .transpose()?;
    let (courses, next) = service::list_mine(&state, &user, cursor, query.limit).await?;
    Ok(Json(MyCoursesEnvelope {
        courses: courses.iter().map(MyCourseResponse::from).collect(),
        next_cursor: next.map(EnrollmentCursor::encode),
    }))
}

#[utoipa::path(
    get, path = "/v1/courses/{id}/students", tag = "analytics", security(("session" = [])),
    params(("id" = Uuid, Path), ("cursor" = Option<String>, Query), ("limit" = Option<u32>, Query),
           ("q" = Option<String>, Query), ("watching" = Option<bool>, Query)),
    responses((status = 200, description = "Paginated course roster", body = StudentsEnvelope),
              (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
              (status = 404, body = ErrorBody), (status = 422, body = ErrorBody), (status = 429, body = ErrorBody),
              (status = 503, body = ErrorBody))
)]
pub(crate) async fn students(
    State(state): State<AppState>,
    actor: AuthUser,
    Path(id): Path<String>,
    query: Result<Query<StudentQuery>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    enforce_user(&state, &policies::ANALYTICS_READ, actor.id).await?;
    let students =
        roster::students(&state, &actor, course_id(&id)?, validated_query(query)?).await?;
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(students),
    ))
}

#[utoipa::path(
    get, path = "/v1/courses/{id}/students.csv", tag = "analytics", security(("session" = [])),
    params(("id" = Uuid, Path), ("q" = Option<String>, Query), ("watching" = Option<bool>, Query)),
    responses((status = 200, description = "Filtered roster as CSV", body = String, content_type = "text/csv",
               headers(("Content-Disposition" = String), ("Cache-Control" = String))),
              (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 422, body = ErrorBody), (status = 429, body = ErrorBody), (status = 503, body = ErrorBody))
)]
pub(crate) async fn export_students(
    State(state): State<AppState>,
    actor: AuthUser,
    Path(id): Path<String>,
    query: Result<Query<ExportQuery>, QueryRejection>,
) -> Result<impl IntoResponse, ApiError> {
    enforce_user(&state, &policies::STUDENT_EXPORT, actor.id).await?;
    let body = roster::export(&state, &actor, course_id(&id)?, validated_query(query)?).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=zeno-students.csv",
            ),
            (header::CACHE_CONTROL, "private, no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    ))
}

#[utoipa::path(
    patch, path = "/v1/courses/{id}/students/{user}", tag = "analytics", security(("session" = [])),
    params(("id" = Uuid, Path), ("user" = Uuid, Path)), request_body = ExtendAccessRequest,
    responses((status = 200, description = "Expiration extended", body = EnrollmentEnvelope),
              (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 409, body = ErrorBody), (status = 429, body = ErrorBody), (status = 503, body = ErrorBody))
)]
pub(crate) async fn extend(
    State(state): State<AppState>,
    actor: AuthUser,
    Path((id, user)): Path<(String, String)>,
    ApiJson(body): ApiJson<ExtendAccessRequest>,
) -> Result<Json<EnrollmentEnvelope>, ApiError> {
    enforce_user(&state, &policies::STUDENT_WRITE, actor.id).await?;
    let row = roster::extend(
        &state,
        &actor,
        course_id(&id)?,
        user_id(&user)?,
        body.expires_at,
    )
    .await?;
    Ok(Json(EnrollmentEnvelope {
        enrollment: EnrollmentResponse::from(&row),
    }))
}

#[utoipa::path(
    post, path = "/v1/courses/{id}/students/{user}/end-sessions", tag = "analytics", security(("session" = [])),
    params(("id" = Uuid, Path), ("user" = Uuid, Path)),
    responses((status = 200, description = "Course sessions ended", body = EndSessionsResponse),
              (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
              (status = 429, body = ErrorBody), (status = 503, body = ErrorBody))
)]
pub(crate) async fn end_sessions(
    State(state): State<AppState>,
    actor: AuthUser,
    Path((id, user)): Path<(String, String)>,
) -> Result<Json<EndSessionsResponse>, ApiError> {
    enforce_user(&state, &policies::STUDENT_WRITE, actor.id).await?;
    let ended = roster::end_sessions(&state, &actor, course_id(&id)?, user_id(&user)?).await?;
    Ok(Json(EndSessionsResponse { ended }))
}

fn user_id(raw: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw).map_err(|_| service::not_found("Student"))
}

fn validated_query<T>(query: Result<Query<T>, QueryRejection>) -> Result<T, ApiError> {
    query.map(|Query(value)| value).map_err(|_| {
        ApiError::validation(vec![FieldError::new(
            "query",
            "Check the query parameters.",
        )])
    })
}
