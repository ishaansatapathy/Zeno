use axum::body::Bytes;
use axum::extract::rejection::{BytesRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use uuid::Uuid;

use crate::auth::extractor::{ApiJson, AuthUser};
use crate::courses::dto::{
    CourseCursor, CourseEnvelope, CourseListEnvelope, CourseResponse, CreateCourseRequest,
    ListCoursesQuery, UpdateCourseRequest, VersionRequest,
};
use crate::courses::service;
use crate::error::{ApiError, ErrorBody, FieldError};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", post(create).get(list))
        .route("/:id", get(show).patch(update).delete(remove))
        .route("/:id/publish", post(publish))
        .route("/:id/unpublish", post(unpublish))
        .route(
            "/:id/thumbnail",
            put(set_thumbnail)
                .delete(clear_thumbnail)
                .layer(crate::images::upload_limit()),
        )
        .merge(crate::courses::lessons::routes::course_router())
        .merge(crate::enrollments::routes::course_router())
        .merge(crate::progress::routes::course_router())
}

fn parse_id(raw: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw).map_err(|_| ApiError::Http {
        status: StatusCode::NOT_FOUND,
        code: "not_found",
        message: "Course not found.".into(),
    })
}

fn header_version(headers: &HeaderMap) -> Result<Option<i32>, ApiError> {
    crate::etag::header_version(headers, "course")
}

fn expected_version(headers: &HeaderMap, body: Option<i32>) -> Result<i32, ApiError> {
    crate::etag::expected_version(headers, body, "course")
}

async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    ApiJson(body): ApiJson<CreateCourseRequest>,
) -> Result<(StatusCode, Json<CourseEnvelope>), ApiError> {
    let course = service::create(&state, &user, body.validate()?).await?;
    Ok((
        StatusCode::CREATED,
        Json(CourseEnvelope {
            course: CourseResponse::build(&state, &course),
        }),
    ))
}

#[utoipa::path(
    get, path = "/v1/courses", tag = "analytics", security(("session" = [])),
    params(("cursor" = Option<String>, Query), ("limit" = Option<u32>, Query)),
    responses((status = 200, description = "Creator's courses", body = CourseListEnvelope),
              (status = 400, body = ErrorBody), (status = 401, body = ErrorBody),
              (status = 403, body = ErrorBody), (status = 422, body = ErrorBody))
)]
pub(crate) async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    query: Result<Query<ListCoursesQuery>, QueryRejection>,
) -> Result<Json<CourseListEnvelope>, ApiError> {
    let Query(query) = query.map_err(|_| {
        ApiError::validation(vec![FieldError::new(
            "query",
            "Check the pagination parameters.",
        )])
    })?;
    let cursor = query
        .cursor
        .as_deref()
        .map(CourseCursor::decode)
        .transpose()?;
    let (courses, next) = service::list(&state, &user, cursor, query.limit).await?;
    Ok(Json(CourseListEnvelope {
        courses: courses
            .iter()
            .map(|course| CourseResponse::build(&state, course))
            .collect(),
        next_cursor: next.map(CourseCursor::encode),
    }))
}

#[utoipa::path(
    get, path = "/v1/courses/{id}", tag = "analytics", security(("session" = [])),
    params(("id" = Uuid, Path)),
    responses((status = 200, description = "Course details", body = CourseEnvelope),
              (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody))
)]
pub(crate) async fn show(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<Json<CourseEnvelope>, ApiError> {
    let course = service::get(&state, &user, parse_id(&id)?).await?;
    Ok(Json(CourseEnvelope {
        course: CourseResponse::build(&state, &course),
    }))
}

async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<UpdateCourseRequest>,
) -> Result<Json<CourseEnvelope>, ApiError> {
    let (body_version, changes) = body.validate()?;
    let version = expected_version(&headers, body_version)?;
    let course = service::update(&state, &user, parse_id(&id)?, version, changes).await?;
    Ok(Json(CourseEnvelope {
        course: CourseResponse::build(&state, &course),
    }))
}

async fn publish(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<VersionRequest>,
) -> Result<Json<CourseEnvelope>, ApiError> {
    let version = expected_version(&headers, Some(body.version))?;
    let course = service::publish(&state, &user, parse_id(&id)?, version).await?;
    Ok(Json(CourseEnvelope {
        course: CourseResponse::build(&state, &course),
    }))
}

async fn unpublish(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
    ApiJson(body): ApiJson<VersionRequest>,
) -> Result<Json<CourseEnvelope>, ApiError> {
    let version = expected_version(&headers, Some(body.version))?;
    let course = service::unpublish(&state, &user, parse_id(&id)?, version).await?;
    Ok(Json(CourseEnvelope {
        course: CourseResponse::build(&state, &course),
    }))
}

async fn remove(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    service::delete(&state, &user, parse_id(&id)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_thumbnail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<Json<CourseEnvelope>, ApiError> {
    let id = parse_id(&id)?;
    let version = header_version(&headers)?;
    let bytes = crate::images::read_upload(&headers, body)?;
    let course = service::set_thumbnail(&state, &user, id, bytes, version).await?;
    Ok(Json(CourseEnvelope {
        course: CourseResponse::build(&state, &course),
    }))
}

async fn clear_thumbnail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<CourseEnvelope>, ApiError> {
    let version = header_version(&headers)?;
    let course = service::clear_thumbnail(&state, &user, parse_id(&id)?, version).await?;
    Ok(Json(CourseEnvelope {
        course: CourseResponse::build(&state, &course),
    }))
}

#[cfg(test)]
mod tests {
    use axum::http::header;

    use super::*;

    #[test]
    fn course_version_headers_say_course() {
        let mut headers = HeaderMap::new();
        let err = expected_version(&headers, None).unwrap_err();
        assert!(format!("{err:?}").contains("course version"));
        headers.insert(header::IF_MATCH, "W/\"7\"".parse().unwrap());
        assert_eq!(expected_version(&headers, None).unwrap(), 7);
    }
}
