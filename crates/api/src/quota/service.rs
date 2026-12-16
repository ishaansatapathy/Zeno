use axum::http::StatusCode;
use uuid::Uuid;

use crate::error::ApiError;
use crate::plans::service as plans;
use crate::quota::repo::{self, Usage};
use crate::state::AppState;
use crate::videos::repo::{self as videos, NewVideoRow, VideoRow};

/// What a person may keep when no limit was set on their account itself: their plan's, else the service's default
/// (kept as the database keeps it, a signed number).
async fn default_quota<'e>(
    db: impl sqlx::PgExecutor<'e>,
    state: &AppState,
    user_id: Uuid,
) -> Result<i64, sqlx::Error> {
    let plan = plans::current(db, user_id).await?;
    Ok(plan.limits.storage_bytes.unwrap_or_else(|| {
        i64::try_from(state.config.default_storage_quota_bytes).unwrap_or(i64::MAX)
    }))
}

pub async fn usage(state: &AppState, user_id: Uuid) -> Result<Usage, ApiError> {
    let default = default_quota(&state.db, state, user_id).await?;
    repo::usage(&state.db, user_id, default, None)
        .await?
        .ok_or_else(|| ApiError::unauthorized("unauthenticated", "Sign in to continue."))
}

/// 1024-based, one decimal, for a sentence a person reads.
pub fn human(bytes: i64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KB", "MB", "GB", "TB"];
    let mut value = bytes.max(0) as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", value as i64, UNITS[0])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// What is said when there is not room. The numbers are in the sentence for a person; a program asks
/// `GET /v1/me/storage`.
pub fn exceeded(usage: &Usage, needed: i64) -> ApiError {
    ApiError::Http {
        status: StatusCode::PAYLOAD_TOO_LARGE,
        code: "storage_quota_exceeded",
        message: format!(
            "Not enough storage: this needs {} and {} of your {} is left. Delete recordings you no longer need to make room.",
            human(needed),
            human(usage.remaining()),
            human(usage.quota_bytes),
        ),
    }
}

/// A look before anything is made, so a request that cannot fit does not start an upload only to abandon it.
/// Not a promise: the check that counts is the one made under the lock when the video is inserted.
pub async fn check_room(state: &AppState, user_id: Uuid, needed: i64) -> Result<(), ApiError> {
    let usage = usage(state, user_id).await?;
    if usage.used_bytes.saturating_add(needed) > usage.quota_bytes {
        return Err(exceeded(&usage, needed));
    }
    let plan = plans::current(&state.db, user_id).await?;
    if let Some(error) = video_limit(&plan, &usage) {
        return Err(error);
    }
    Ok(())
}

/// What is said when the plan allows no more videos. It names the plan and the number, so the person knows which
/// limit it is and what to do.
pub fn video_limit(plan: &plans::Plan, usage: &Usage) -> Option<ApiError> {
    let max = plan.limits.videos?;
    (usage.videos >= max).then(|| ApiError::Http {
        status: StatusCode::FORBIDDEN,
        code: "video_limit_reached",
        message: format!(
            "Your {} plan allows {max} videos and you have {}. Delete one you no longer need, or move to a bigger plan, to add more.",
            plan.name, usage.videos,
        ),
    })
}

pub enum InsertError {
    /// There is not room for this video.
    Full(Usage),
    /// The plan allows no more videos; carries what to say.
    PlanLimit(ApiError),
    Db(sqlx::Error),
}

impl From<sqlx::Error> for InsertError {
    fn from(err: sqlx::Error) -> Self {
        InsertError::Db(err)
    }
}

/// Adds the video if the person's room holds it, and not otherwise. The room is counted and the row added in
/// one transaction that holds the person's lock, so uploads started at the same moment cannot all be told
/// there is room for the last of it. `needed` is what to hold back: the size for a file with one, one byte for
/// a recording whose size is not known yet (its parts are checked as they come, see `check_part`).
pub async fn insert_within_room(
    state: &AppState,
    video: &NewVideoRow<'_>,
    needed: i64,
) -> Result<VideoRow, InsertError> {
    let mut tx = state.db.begin().await?;
    if !repo::lock(&mut *tx, video.owner_id).await? {
        // The account is gone: the insert would fail on the foreign key all the same.
        return Err(InsertError::Db(sqlx::Error::RowNotFound));
    }
    let default = default_quota(&mut *tx, state, video.owner_id).await?;
    let usage = repo::usage(&mut *tx, video.owner_id, default, None)
        .await?
        .ok_or(InsertError::Db(sqlx::Error::RowNotFound))?;
    if usage.used_bytes.saturating_add(needed) > usage.quota_bytes {
        return Err(InsertError::Full(usage));
    }
    // Counted under the account's lock, like the bytes: two uploads started together cannot both take the last place.
    let plan = plans::current(&mut *tx, video.owner_id).await?;
    if let Some(error) = video_limit(&plan, &usage) {
        return Err(InsertError::PlanLimit(error));
    }
    let row = videos::insert(&mut *tx, video).await?;
    tx.commit().await?;
    Ok(row)
}

/// Reserve the signed part's end offset under the same account lock as upload creation.
pub async fn reserve_part(
    state: &AppState,
    user_id: Uuid,
    video_id: Uuid,
    end_offset: i64,
) -> Result<(), ApiError> {
    let mut tx = state.db.begin().await?;
    lock_account(&mut tx, user_id).await?;
    let current: Option<i64> = sqlx::query_scalar(
        "select upload_reserved_bytes from videos where id=$1 and owner_id=$2 and streaming \
         and status='uploading' and deleted_at is null for update",
    )
    .bind(video_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let current = current.ok_or_else(|| ApiError::Http {
        status: StatusCode::CONFLICT,
        code: "not_streaming",
        message: "This recording is no longer accepting parts.".into(),
    })?;
    if end_offset > current {
        ensure_final_size(&mut tx, state, user_id, video_id, end_offset).await?;
        sqlx::query("update videos set upload_reserved_bytes=$2 where id=$1")
            .bind(video_id)
            .bind(end_offset)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn lock_account(db: &mut sqlx::PgConnection, user_id: Uuid) -> Result<(), ApiError> {
    if !repo::lock(db, user_id).await? {
        return Err(ApiError::unauthorized(
            "unauthenticated",
            "Sign in to continue.",
        ));
    }
    Ok(())
}

pub async fn ensure_final_size(
    db: &mut sqlx::PgConnection,
    state: &AppState,
    user_id: Uuid,
    video_id: Uuid,
    size: i64,
) -> Result<(), ApiError> {
    let default = default_quota(&mut *db, state, user_id).await?;
    let usage = repo::usage(db, user_id, default, Some(video_id))
        .await?
        .ok_or_else(|| ApiError::unauthorized("unauthenticated", "Sign in to continue."))?;
    if usage.used_bytes.saturating_add(size) > usage.quota_bytes {
        return Err(exceeded(&usage, size));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::human;

    #[test]
    fn sizes_read_as_a_person_would_say_them() {
        assert_eq!(human(0), "0 bytes");
        assert_eq!(human(1023), "1023 bytes");
        assert_eq!(human(1024), "1.0 KB");
        assert_eq!(human(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(human(25 * 1024 * 1024 * 1024), "25.0 GB");
        assert_eq!(human(1536 * 1024 * 1024), "1.5 GB");
        assert_eq!(human(-5), "0 bytes");
    }
}
