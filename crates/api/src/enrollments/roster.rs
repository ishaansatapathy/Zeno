use axum::body::{Body, Bytes};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use futures_util::{stream, StreamExt};
use serde::Deserialize;
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use super::dto::{EnrollmentCursor, StudentResponse, StudentsEnvelope};
use super::repo::{self, EnrollmentRow, StudentRow};
use super::service::{ensure_owner, not_found, page_limit, COURSE_ROLES};
use crate::auth::extractor::AuthUser;
use crate::error::{ApiError, FieldError};
use crate::playback;
use crate::state::AppState;

const IDLE_SECONDS: f64 = playback::service::IDLE_AFTER_SECS as f64;
const EXPORT_PAGE_SIZE: i64 = 250;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct StudentQuery {
    cursor: Option<String>,
    limit: Option<u32>,
    q: Option<String>,
    #[serde(default)]
    watching: bool,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(crate) struct ExportQuery {
    q: Option<String>,
    #[serde(default)]
    watching: bool,
}

struct Filter {
    pattern: Option<String>,
    watching: bool,
}

impl Filter {
    fn new(q: Option<String>, watching: bool) -> Result<Self, ApiError> {
        let q = q.as_deref().unwrap_or_default().trim();
        if q.chars().count() > 120 || q.chars().any(char::is_control) {
            return Err(ApiError::validation(vec![FieldError::new(
                "q",
                "Use up to 120 printable characters.",
            )]));
        }
        let pattern = (!q.is_empty()).then(|| {
            format!(
                "%{}%",
                q.replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            )
        });
        Ok(Self { pattern, watching })
    }
}

async fn snapshot(
    state: &AppState,
    actor: &AuthUser,
    course: Uuid,
) -> Result<Transaction<'static, Postgres>, ApiError> {
    actor.require_role(COURSE_ROLES)?;
    let mut tx = state.db.begin().await?;
    sqlx::query("set transaction isolation level repeatable read read only")
        .execute(&mut *tx)
        .await?;
    sqlx::query("set local statement_timeout = '10s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("set local idle_in_transaction_session_timeout = '30s'")
        .execute(&mut *tx)
        .await?;
    let course = repo::find_course(&mut *tx, course)
        .await?
        .ok_or_else(|| not_found("Course"))?;
    ensure_owner(actor, course.creator_id)?;
    Ok(tx)
}

pub(super) async fn students(
    state: &AppState,
    actor: &AuthUser,
    course: Uuid,
    query: StudentQuery,
) -> Result<StudentsEnvelope, ApiError> {
    let mut tx = snapshot(state, actor, course).await?;
    let cursor = query
        .cursor
        .as_deref()
        .map(EnrollmentCursor::decode)
        .transpose()?;
    let filter = Filter::new(query.q, query.watching)?;
    let (rows, next) = page(
        &mut tx,
        course,
        &filter,
        cursor,
        page_limit(query.limit),
        true,
    )
    .await?;
    let (lesson_count, watching_now) = sqlx::query_as(
        "select (select count(*) from lessons where course_id=$1 and deleted_at is null and video_id is not null),
                (select count(distinct viewer_id) from course_active_student_streams($1,$2))",
    ).bind(course).bind(IDLE_SECONDS).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(StudentsEnvelope {
        students: rows.iter().map(StudentResponse::from).collect(),
        next_cursor: next.map(EnrollmentCursor::encode),
        lesson_count,
        watching_now,
    })
}

async fn page(
    db: &mut PgConnection,
    course: Uuid,
    filter: &Filter,
    cursor: Option<EnrollmentCursor>,
    limit: i64,
    include_risk: bool,
) -> Result<(Vec<StudentRow>, Option<EnrollmentCursor>), sqlx::Error> {
    let mut rows: Vec<StudentRow> = sqlx::query_as(
        "with active as materialized (
             select viewer_id,count(distinct device_id) as devices
             from course_active_student_streams($1,$7) group by viewer_id
         ), page as materialized (
             select e.*,u.name,u.email,u.phone,coalesce(a.devices,0) as active_devices
             from enrollments e join users u on u.id=e.user_id
             left join active a on a.viewer_id=e.user_id
             where e.course_id=$1 and ($2::timestamptz is null or (e.created_at,e.id)<($2,$3))
               and ($4::text is null or u.name ilike $4 or u.email ilike $4 or u.phone ilike $4)
               and (not $5 or a.viewer_id is not null)
             order by e.created_at desc,e.id desc limit $6
         )
         select p.*, progress.lessons_completed, greatest(progress.last_progress, playback.last_play) as last_seen_at,
                case when $8 then account_playback_risk(p.user_id,$1) else 0 end as risk_score
         from page p
         cross join lateral (
             select count(*) filter (where lp.completed_at is not null and l.deleted_at is null
                                     and l.video_id is not null) as lessons_completed,
                    max(lp.last_watched_at) as last_progress
             from lesson_progress lp join lessons l on l.id=lp.lesson_id
             where lp.user_id=p.user_id and l.course_id=$1
         ) progress
         cross join lateral (
             select max(s.last_seen_at) as last_play
             from playback_sessions s join lessons l on l.id=s.lesson_id
             where s.user_id=p.user_id and l.course_id=$1
         ) playback
         order by p.created_at desc,p.id desc",
    ).bind(course).bind(cursor.map(|value| value.created_at)).bind(cursor.map(|value| value.id))
     .bind(&filter.pattern).bind(filter.watching).bind(limit + 1).bind(IDLE_SECONDS).bind(include_risk)
     .fetch_all(db).await?;
    let next = if rows.len() > limit as usize {
        rows.pop();
        rows.last().map(|row| EnrollmentCursor {
            created_at: row.enrollment.created_at,
            id: row.enrollment.id,
        })
    } else {
        None
    };
    Ok((rows, next))
}

pub(super) async fn export(
    state: &AppState,
    actor: &AuthUser,
    course: Uuid,
    query: ExportQuery,
) -> Result<Body, ApiError> {
    let mut tx = snapshot(state, actor, course).await?;
    let filter = Filter::new(query.q, query.watching)?;
    let (first, next) = page(&mut tx, course, &filter, None, EXPORT_PAGE_SIZE, false).await?;
    let now = Utc::now();
    let mut initial = String::from("\u{feff}Name,Email,Phone,Access,Expires (UTC),Lessons completed,Last seen (UTC),Active devices\r\n");
    append_csv(&mut initial, &first, now);
    let rest = stream::try_unfold(
        (tx, filter, next),
        move |(mut tx, filter, next)| async move {
            let Some(cursor) = next else {
                tx.commit().await?;
                return Ok::<_, sqlx::Error>(None);
            };
            let (rows, next) = page(
                &mut tx,
                course,
                &filter,
                Some(cursor),
                EXPORT_PAGE_SIZE,
                false,
            )
            .await?;
            let mut chunk = String::new();
            append_csv(&mut chunk, &rows, now);
            Ok(Some((Bytes::from(chunk), (tx, filter, next))))
        },
    );
    Ok(Body::from_stream(
        stream::once(async { Ok::<_, sqlx::Error>(Bytes::from(initial)) }).chain(rest),
    ))
}

fn append_csv(output: &mut String, rows: &[StudentRow], now: DateTime<Utc>) {
    for row in rows {
        let enrollment = &row.enrollment;
        let access = if enrollment.revoked_at.is_some() {
            "Revoked"
        } else if enrollment.expires_at.is_some_and(|expiry| expiry <= now) {
            "Expired"
        } else {
            "Active"
        };
        let fields = [
            row.name.clone(),
            row.email.clone().unwrap_or_default(),
            row.phone.clone().unwrap_or_default(),
            access.into(),
            enrollment
                .expires_at
                .map(|time| time.to_rfc3339())
                .unwrap_or_default(),
            row.lessons_completed.to_string(),
            row.last_seen_at
                .map(|time| time.to_rfc3339())
                .unwrap_or_default(),
            row.active_devices.to_string(),
        ];
        for (index, field) in fields.iter().enumerate() {
            if index > 0 {
                output.push(',');
            }
            output.push('"');
            if field
                .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
                .starts_with(['=', '+', '-', '@'])
                || field.starts_with(['\t', '\r', '\n'])
            {
                output.push('\'');
            }
            output.push_str(&field.replace('"', "\"\""));
            output.push('"');
        }
        output.push_str("\r\n");
    }
}

async fn locked_student(
    tx: &mut PgConnection,
    actor: &AuthUser,
    course: Uuid,
    user: Uuid,
) -> Result<EnrollmentRow, ApiError> {
    actor.require_role(COURSE_ROLES)?;
    let course = repo::lock_course(tx, course)
        .await?
        .ok_or_else(|| not_found("Course"))?;
    ensure_owner(actor, course.creator_id)?;
    sqlx::query_as("select * from enrollments where course_id=$1 and user_id=$2 for update")
        .bind(course.id)
        .bind(user)
        .fetch_optional(tx)
        .await?
        .ok_or_else(|| not_found("Student"))
}

pub(super) async fn extend(
    state: &AppState,
    actor: &AuthUser,
    course: Uuid,
    user: Uuid,
    expiry: DateTime<Utc>,
) -> Result<EnrollmentRow, ApiError> {
    let mut tx = state.db.begin().await?;
    let current = locked_student(&mut tx, actor, course, user).await?;
    // PostgreSQL timestamps have microsecond precision. Compare the value we can store so that
    // a retry with nanosecond input cannot create another audit event.
    let expiry = DateTime::from_timestamp_micros(expiry.timestamp_micros()).unwrap_or(expiry);
    if expiry <= Utc::now() {
        return Err(ApiError::validation(vec![FieldError::new(
            "expires_at",
            "Choose a future expiration.",
        )]));
    }
    if current.revoked_at.is_some() {
        return Err(conflict(
            "access_revoked",
            "Revoked access must be restored before extending it.",
        ));
    }
    let previous = current
        .expires_at
        .ok_or_else(|| conflict("unlimited_access", "This enrollment has no expiration."))?;
    if expiry < previous {
        return Err(conflict(
            "expiry_not_extended",
            "Choose a date later than the current expiration.",
        ));
    }
    if expiry == previous {
        return Ok(current);
    }
    let updated = sqlx::query_as(
        "update enrollments set expires_at=$2,updated_at=now() where id=$1 returning *",
    )
    .bind(current.id)
    .bind(expiry)
    .fetch_one(&mut *tx)
    .await?;
    let reason = format!("{} to {}", previous.to_rfc3339(), expiry.to_rfc3339());
    repo::record_event(
        &mut tx,
        current.id,
        Some(actor.id),
        "extended",
        current.source,
        Some(&reason),
    )
    .await?;
    tx.commit().await?;
    Ok(updated)
}

pub(super) async fn end_sessions(
    state: &AppState,
    actor: &AuthUser,
    course: Uuid,
    user: Uuid,
) -> Result<u64, ApiError> {
    let mut tx = state.db.begin().await?;
    let current = locked_student(&mut tx, actor, course, user).await?;
    playback::repo::lock_user(&mut tx, user).await?;
    let ended = sqlx::query(
        "update playback_sessions s set ended_at=now(),end_reason='stopped'
         from lessons l where s.lesson_id=l.id and l.course_id=$1 and s.user_id=$2 and s.ended_at is null",
    ).bind(course).bind(user).execute(&mut *tx).await?.rows_affected();
    if ended > 0 {
        let reason = format!("Ended {ended} course playback sessions.");
        repo::record_event(
            &mut tx,
            current.id,
            Some(actor.id),
            "sessions_stopped",
            current.source,
            Some(&reason),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(ended)
}

fn conflict(code: &'static str, message: &str) -> ApiError {
    ApiError::Http {
        status: StatusCode::CONFLICT,
        code,
        message: message.into(),
    }
}
