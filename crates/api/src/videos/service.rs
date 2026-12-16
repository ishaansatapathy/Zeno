use std::time::Duration;

use axum::http::StatusCode;
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;
use zeno_core::jobs;
use zeno_core::model::{Role, VideoStatus};
use zeno_core::storage::StorageError;

use crate::auth::extractor::AuthUser;
use crate::auth::limits::{self, HOUR};
use crate::error::ApiError;
use crate::quota::service::{self as quota, InsertError};
use crate::state::AppState;
use crate::videos::dto::{NewStreaming, NewVideo, PartUrl, UploadResponse};
use crate::videos::plan::PartPlan;
use crate::videos::repo::{self, NewVideoRow, VideoRow};

/// Upload URLs stay valid this long; a client that needs more asks for fresh ones.
const URL_TTL: Duration = Duration::from_secs(60 * 60);
const MAX_UPLOADS_PER_HOUR: u64 = 30;
const MAX_UNFINISHED_UPLOADS: i64 = 10;
/// Parts a person may ask for in an hour: a recording of several hours at the largest rate needs hundreds.
const MAX_PARTS_PER_HOUR: u64 = 2000;
/// S3's own ceiling on the parts of one object.
const MAX_STREAMING_PARTS: u64 = 10_000;
/// An upload nobody finished within this long is abandoned and cleaned up.
pub const STALE_UPLOAD_HOURS: i32 = 24;
/// Source objects are never served, so they carry a type no browser will render.
const SOURCE_CONTENT_TYPE: &str = "application/octet-stream";
/// How long a request that lost a completion race waits for the winner to commit.
const COMPLETION_WAIT: Duration = Duration::from_secs(20);
const CREATOR_ROLES: &[Role] = &[Role::Creator, Role::Admin];

fn not_found() -> ApiError {
    ApiError::Http {
        status: StatusCode::NOT_FOUND,
        code: "not_found",
        message: "Video not found.".into(),
    }
}

fn conflict(code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError::Http {
        status: StatusCode::CONFLICT,
        code,
        message: message.into(),
    }
}

fn storage_error(err: StorageError) -> ApiError {
    match err {
        StorageError::Transport(_)
        | StorageError::Http {
            status: 500..=599, ..
        } => {
            tracing::error!(error = ?err, "storage unavailable");
            ApiError::Unavailable("storage unavailable")
        }
        other => ApiError::Internal(other.into()),
    }
}

fn source_key(video_id: Uuid) -> String {
    format!("uploads/{video_id}/source")
}

/// Someone else's video looks exactly like one that doesn't exist.
async fn load_owned(state: &AppState, user: &AuthUser, id: Uuid) -> Result<VideoRow, ApiError> {
    user.require_role(CREATOR_ROLES)?;
    repo::find(&state.db, id)
        .await?
        .filter(|video| video.owner_id == user.id)
        .ok_or_else(not_found)
}

fn plan_of(video: &VideoRow) -> PartPlan {
    PartPlan::from_parts(video.size_bytes as u64, video.part_size as u64)
}

fn part_urls(state: &AppState, video: &VideoRow, upload_id: &str, numbers: &[u16]) -> Vec<PartUrl> {
    let plan = plan_of(video);
    numbers
        .iter()
        .filter_map(|&number| {
            let size = plan.size_of(number)?;
            let url = state
                .store
                .presign_part(&video.source_key, upload_id, number, size, URL_TTL);
            Some(PartUrl {
                number,
                size,
                url: url.to_string(),
            })
        })
        .collect()
}

fn upload_response(
    state: &AppState,
    video: &VideoRow,
    upload_id: &str,
    uploaded: Vec<u16>,
    missing: &[u16],
) -> UploadResponse {
    let plan = plan_of(video);
    UploadResponse {
        part_size: plan.part_size,
        total_parts: plan.count,
        uploaded,
        parts: part_urls(state, video, upload_id, missing),
        expires_at: Utc::now() + chrono::Duration::from_std(URL_TTL).unwrap_or_default(),
    }
}

pub async fn create(
    state: &AppState,
    user: &AuthUser,
    input: NewVideo,
) -> Result<(VideoRow, UploadResponse), ApiError> {
    user.require_role(CREATOR_ROLES)?;
    limits::enforce(
        &*state.counters,
        &format!("video:create:{}", user.id),
        MAX_UPLOADS_PER_HOUR,
        HOUR,
    )
    .await?;
    if repo::count_uploading(&state.db, user.id).await? >= MAX_UNFINISHED_UPLOADS {
        return Err(ApiError::Http {
            status: StatusCode::TOO_MANY_REQUESTS,
            code: "too_many_uploads",
            message: "Finish or cancel your unfinished uploads before starting another.".into(),
        });
    }

    // Before anything is made in storage: a file that cannot fit is told so now. The count that decides is the
    // one made under the person's lock when the row is added, below.
    let size = i64::try_from(input.size_bytes).unwrap_or(i64::MAX);
    quota::check_room(state, user.id, size).await?;

    let id = Uuid::new_v4();
    let key = source_key(id);
    let plan = PartPlan::new(input.size_bytes);
    let upload_id = state
        .store
        .create_multipart(&key, SOURCE_CONTENT_TYPE)
        .await
        .map_err(storage_error)?;

    let row = NewVideoRow {
        id,
        owner_id: user.id,
        title: &input.title,
        original_filename: &input.filename,
        content_type: &input.content_type,
        size_bytes: input.size_bytes as i64,
        part_size: plan.part_size as i64,
        streaming: false,
        source_key: &key,
        upload_id: &upload_id,
    };
    let video = match quota::insert_within_room(state, &row, size).await {
        Ok(video) => video,
        Err(failure) => {
            // Don't leave a multipart upload (which storage bills for) with no row pointing at it.
            if let Err(abort_err) = state.store.abort_multipart(&key, &upload_id).await {
                tracing::error!(error = ?abort_err, "could not abort orphaned upload");
            }
            return Err(match failure {
                InsertError::Full(usage) => quota::exceeded(&usage, size),
                InsertError::PlanLimit(error) => error,
                InsertError::Db(err) => err.into(),
            });
        }
    };
    let numbers: Vec<u16> = plan.numbers().collect();
    let upload = upload_response(state, &video, &upload_id, Vec::new(), &numbers);
    Ok((video, upload))
}

/// Starts an upload for a recording that is still being made. There is no size yet and so no plan:
/// parts are asked for one at a time (`part_url`), and the size is stated at the end (`complete`).
pub async fn create_streaming(
    state: &AppState,
    user: &AuthUser,
    input: NewStreaming,
) -> Result<(VideoRow, UploadResponse), ApiError> {
    user.require_role(CREATOR_ROLES)?;
    limits::enforce(
        &*state.counters,
        &format!("video:create:{}", user.id),
        MAX_UPLOADS_PER_HOUR,
        HOUR,
    )
    .await?;
    if let Some(id) = input.id {
        if let Some(video) = repo::find(&state.db, id).await? {
            return replay_streaming(&input, user, video);
        }
    }
    if repo::count_uploading(&state.db, user.id).await? >= MAX_UNFINISHED_UPLOADS {
        return Err(ApiError::Http {
            status: StatusCode::TOO_MANY_REQUESTS,
            code: "too_many_uploads",
            message: "Finish or cancel your unfinished uploads before starting another.".into(),
        });
    }
    // The size is not known until the recording ends, but a person with no room at all is told now, not at the
    // first part; each part is checked as it comes (`part_url`).
    quota::check_room(state, user.id, 1).await?;
    let id = input.id.unwrap_or_else(Uuid::new_v4);
    let key = source_key(id);
    let upload_id = state
        .store
        .create_multipart(&key, SOURCE_CONTENT_TYPE)
        .await
        .map_err(storage_error)?;
    let row = NewVideoRow {
        id,
        owner_id: user.id,
        title: &input.title,
        original_filename: &input.filename,
        content_type: &input.content_type,
        size_bytes: 0,
        part_size: input.part_size as i64,
        streaming: true,
        source_key: &key,
        upload_id: &upload_id,
    };
    let video = match quota::insert_within_room(state, &row, 1).await {
        Ok(video) => video,
        Err(InsertError::Full(usage)) => {
            if let Err(abort_err) = state.store.abort_multipart(&key, &upload_id).await {
                tracing::error!(error = ?abort_err, "could not abort orphaned upload");
            }
            return Err(quota::exceeded(&usage, 1));
        }
        Err(InsertError::PlanLimit(error)) => {
            if let Err(abort_err) = state.store.abort_multipart(&key, &upload_id).await {
                tracing::error!(error = ?abort_err, "could not abort orphaned upload");
            }
            return Err(error);
        }
        Err(InsertError::Db(err)) => {
            if let Err(abort_err) = state.store.abort_multipart(&key, &upload_id).await {
                tracing::error!(error = ?abort_err, "could not abort orphaned upload");
            }
            if err
                .as_database_error()
                .is_some_and(|db| db.code().as_deref() == Some("23505"))
            {
                if let Some(video) = repo::find(&state.db, id).await? {
                    return replay_streaming(&input, user, video);
                }
                return Err(streaming_id_conflict());
            }
            return Err(err.into());
        }
    };
    Ok((video, empty_stream_upload(input.part_size)))
}

fn empty_stream_upload(part_size: u64) -> UploadResponse {
    UploadResponse {
        part_size,
        total_parts: 0,
        uploaded: Vec::new(),
        parts: Vec::new(),
        expires_at: Utc::now() + chrono::Duration::from_std(URL_TTL).unwrap_or_default(),
    }
}

fn streaming_id_conflict() -> ApiError {
    conflict(
        "streaming_id_conflict",
        "This recording id is already used by another upload or its upload has ended.",
    )
}

fn replay_streaming(
    input: &NewStreaming,
    user: &AuthUser,
    video: VideoRow,
) -> Result<(VideoRow, UploadResponse), ApiError> {
    if video.owner_id != user.id
        || !video.streaming
        || video.status != VideoStatus::Uploading
        || video.title != input.title
        || video.original_filename != input.filename
        || video.content_type != input.content_type
        || video.part_size != input.part_size as i64
    {
        return Err(streaming_id_conflict());
    }
    Ok((video, empty_stream_upload(input.part_size)))
}

/// The URL for one more part of a streaming upload, signed for exactly its length. Asking again for
/// the same part gives a fresh URL: a client that lost its answer, or whose URL expired, just asks.
pub async fn part_url(
    state: &AppState,
    user: &AuthUser,
    id: Uuid,
    number: u16,
    size: u64,
    last: bool,
) -> Result<(PartUrl, chrono::DateTime<Utc>), ApiError> {
    let video = load_owned(state, user, id).await?;
    let (Some(upload_id), VideoStatus::Uploading, true) =
        (video.upload_id.clone(), video.status, video.streaming)
    else {
        return Err(conflict(
            "not_streaming",
            "Only an upload still in progress, started as a recording, takes parts one at a time.",
        ));
    };
    limits::enforce(
        &*state.counters,
        &format!("video:part:{}", user.id),
        MAX_PARTS_PER_HOUR,
        HOUR,
    )
    .await?;
    let part_size = video.part_size as u64;
    let most = state
        .config
        .max_upload_bytes
        .div_ceil(part_size)
        .min(MAX_STREAMING_PARTS);
    let mut problems = Vec::new();
    if number == 0 || u64::from(number) > most {
        problems.push(crate::error::FieldError::new(
            "number",
            format!("Parts are numbered from 1 to {most}."),
        ));
    }
    let right_size = if last {
        (1..=part_size).contains(&size)
    } else {
        size == part_size
    };
    if !right_size {
        problems.push(crate::error::FieldError::new(
            "size",
            if last {
                format!("The last part is from 1 to {part_size} bytes.")
            } else {
                format!("A part that is not the last is exactly {part_size} bytes.")
            },
        ));
    }
    if !problems.is_empty() {
        return Err(ApiError::validation(problems));
    }
    // Where this part ends in the recording: the parts before it are all full, so it is known. The recorder is
    // told while it still has the whole recording on its own disk.
    let end = (u64::from(number) - 1)
        .saturating_mul(part_size)
        .saturating_add(size);
    quota::reserve_part(
        state,
        user.id,
        video.id,
        i64::try_from(end).unwrap_or(i64::MAX),
    )
    .await?;
    let url = state
        .store
        .presign_part(&video.source_key, &upload_id, number, size, URL_TTL);
    Ok((
        PartUrl {
            number,
            size,
            url: url.to_string(),
        },
        Utc::now() + chrono::Duration::from_std(URL_TTL).unwrap_or_default(),
    ))
}

pub async fn get(state: &AppState, user: &AuthUser, id: Uuid) -> Result<VideoRow, ApiError> {
    let video = repo::find(&state.db, id).await?.ok_or_else(not_found)?;
    if video.owner_id != user.id && user.role != Role::Admin {
        return Err(not_found());
    }
    Ok(video)
}

/// For a client that was interrupted or whose URLs expired: what storage already has, and
/// fresh URLs for only the parts that are missing (or have the wrong size and must be redone).
pub async fn resume(
    state: &AppState,
    user: &AuthUser,
    id: Uuid,
) -> Result<(VideoRow, UploadResponse), ApiError> {
    let video = load_owned(state, user, id).await?;
    let (Some(upload_id), VideoStatus::Uploading) = (video.upload_id.clone(), video.status) else {
        return Err(conflict(
            "not_uploading",
            "This video is no longer accepting uploads.",
        ));
    };
    let held = match state.store.list_parts(&video.source_key, &upload_id).await {
        Ok(parts) => parts,
        Err(StorageError::NotFound) => {
            if state
                .store
                .head(&video.source_key)
                .await
                .map_err(storage_error)?
                .is_some()
            {
                return Err(conflict(
                    "not_uploading",
                    "The file has been assembled. Complete the upload to queue processing.",
                ));
            }
            Vec::new()
        }
        Err(err) => return Err(storage_error(err)),
    };
    if video.streaming {
        // No plan yet, so no list of what is missing: say which full parts storage holds, and the
        // client, which knows what it has, carries on from there.
        let part_size = video.part_size as u64;
        let uploaded = held
            .iter()
            .filter(|part| part.size == part_size)
            .map(|part| part.number)
            .collect();
        let response = UploadResponse {
            part_size,
            total_parts: 0,
            uploaded,
            parts: Vec::new(),
            expires_at: Utc::now() + chrono::Duration::from_std(URL_TTL).unwrap_or_default(),
        };
        return Ok((video, response));
    }
    let plan = plan_of(&video);
    let (uploaded, missing) = split_parts(&plan, &held);
    let response = upload_response(state, &video, &upload_id, uploaded, &missing);
    Ok((video, response))
}

/// Splits the plan into parts storage holds correctly and parts still needed.
fn split_parts(plan: &PartPlan, held: &[zeno_core::storage::PartInfo]) -> (Vec<u16>, Vec<u16>) {
    let mut uploaded = Vec::new();
    let mut missing = Vec::new();
    for number in plan.numbers() {
        let complete = held
            .iter()
            .any(|part| part.number == number && Some(part.size) == plan.size_of(number));
        if complete {
            uploaded.push(number);
        } else {
            missing.push(number);
        }
    }
    (uploaded, missing)
}

/// Verifies against storage (never the client) that every part is present with exactly the
/// planned length, stitches them together, then queues transcoding in the same transaction
/// that marks the video as processing. Safe to call repeatedly.
pub async fn complete(
    state: &AppState,
    user: &AuthUser,
    id: Uuid,
    declared: Option<u64>,
) -> Result<VideoRow, ApiError> {
    let video = load_owned(state, user, id).await?;
    match video.status {
        VideoStatus::Processing | VideoStatus::Ready => return Ok(video),
        VideoStatus::Failed => {
            return Err(conflict(
                "video_failed",
                "This video could not be processed.",
            ))
        }
        VideoStatus::Uploading => {}
    }
    let upload_id = video.upload_id.clone().ok_or_else(|| {
        conflict(
            "not_uploading",
            "This video is no longer accepting uploads.",
        )
    })?;
    // The size the finished object must have. For a file picked from disk it was declared at the start; for
    // a recording it is stated now, and the part plan follows from it as it would have at the start.
    let size = if video.streaming {
        match declared {
            Some(size) if size > 0 && size <= state.config.max_upload_bytes => size,
            _ => {
                return Err(ApiError::validation(vec![crate::error::FieldError::new(
                    "size_bytes",
                    "Say how big the recording ended up (more than 0, and within the limit).",
                )]))
            }
        }
    } else {
        if declared.is_some_and(|said| said != video.size_bytes as u64) {
            return Err(ApiError::validation(vec![crate::error::FieldError::new(
                "size_bytes",
                "That is not the size this upload was started with.",
            )]));
        }
        video.size_bytes as u64
    };
    let plan = PartPlan::from_parts(size, video.part_size as u64);

    match state.store.list_parts(&video.source_key, &upload_id).await {
        Ok(held) => {
            let (_, missing) = split_parts(&plan, &held);
            if !missing.is_empty() || held.len() != usize::from(plan.count) {
                let numbers = missing
                    .iter()
                    .map(u16::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(conflict(
                    "upload_incomplete",
                    format!(
                        "Parts {numbers} are missing or have the wrong size. Request fresh URLs and upload them.",
                    ),
                ));
            }
            let etags: Vec<String> = held.iter().map(|part| part.etag.clone()).collect();
            match state
                .store
                .complete_multipart(&video.source_key, &upload_id, &etags)
                .await
            {
                Ok(()) | Err(StorageError::NotFound) => {}
                Err(err) => return Err(storage_error(err)),
            }
        }
        // The previous request may have assembled the object before committing the DB update.
        Err(StorageError::NotFound) => {}
        Err(err) => return Err(storage_error(err)),
    }

    let stored = state
        .store
        .head(&video.source_key)
        .await
        .map_err(storage_error)?;
    let Some(stored) = stored else {
        return already_completed_or(state, id, "upload_expired").await;
    };
    if stored != size {
        tracing::error!(video_id = %id, expected = size, ?stored, "assembled object has the wrong size");
        // A retry can declare the wrong size. Leave the object for a retry with the correct size.
        return Err(conflict(
            "size_mismatch",
            "The uploaded file does not match its declared size.",
        ));
    }

    let mut tx = state.db.begin().await?;
    if video.streaming {
        quota::lock_account(&mut tx, video.owner_id).await?;
        if let Some(current) = repo::find(&mut *tx, id).await? {
            if matches!(current.status, VideoStatus::Processing | VideoStatus::Ready) {
                return Ok(current);
            }
        }
        quota::ensure_final_size(&mut tx, state, video.owner_id, id, size as i64).await?;
    }
    let updated = repo::mark_processing(&mut *tx, id, size as i64).await?;
    if updated.is_some() {
        jobs::enqueue(&mut *tx, "transcode", &json!({ "video_id": id })).await?;
    }
    tx.commit().await?;
    match updated {
        Some(video) => Ok(video),
        None => already_completed_or(state, id, "upload_expired").await,
    }
}

/// Called when storage says the upload is already assembled (or gone). Usually that means a
/// concurrent request is completing it right now and has not committed yet, so wait briefly
/// for it to finish; only if the video never moves on is the upload really lost.
async fn already_completed_or(
    state: &AppState,
    id: Uuid,
    code: &'static str,
) -> Result<VideoRow, ApiError> {
    let deadline = tokio::time::Instant::now() + COMPLETION_WAIT;
    loop {
        let video = repo::find(&state.db, id).await?.ok_or_else(not_found)?;
        match video.status {
            VideoStatus::Processing | VideoStatus::Ready => return Ok(video),
            VideoStatus::Failed => {
                return Err(conflict(
                    "video_failed",
                    "This video could not be processed.",
                ))
            }
            VideoStatus::Uploading if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            VideoStatus::Uploading => {
                return Err(conflict(
                    code,
                    "This upload is no longer available. Start a new upload.",
                ))
            }
        }
    }
}

pub async fn abort(state: &AppState, user: &AuthUser, id: Uuid) -> Result<(), ApiError> {
    let video = load_owned(state, user, id).await?;
    if !discard_upload(state, &video).await? {
        return Err(conflict(
            "not_abortable",
            "Only an unfinished upload can be cancelled.",
        ));
    }
    Ok(())
}

async fn discard_upload(state: &AppState, video: &VideoRow) -> Result<bool, ApiError> {
    let mut tx = state.db.begin().await?;
    // Reserve the row for cancellation before touching storage. If completion won the row,
    // this request must leave the published source alone.
    if !repo::delete_uploading(&mut *tx, video.id).await? {
        return Ok(false);
    }
    if let Some(upload_id) = &video.upload_id {
        state
            .store
            .abort_multipart(&video.source_key, upload_id)
            .await
            .map_err(storage_error)?;
    }
    // A request may have assembled the object before the database could queue processing.
    state
        .store
        .delete(&video.source_key)
        .await
        .map_err(storage_error)?;
    tx.commit().await?;
    Ok(true)
}

/// Deleting an unfinished upload cancels it; anything else is marked deleted at once (so it
/// stops being served) and its storage is removed later by `purge_deleted`.
pub async fn delete(state: &AppState, user: &AuthUser, id: Uuid) -> Result<(), ApiError> {
    let video = load_owned(state, user, id).await?;
    if video.status == VideoStatus::Uploading {
        return abort(state, user, id).await;
    }
    let mut tx = state.db.begin().await?;
    if !take_down(&mut tx, id).await? {
        return Err(not_found());
    }
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn take_down(db: &mut sqlx::PgConnection, id: Uuid) -> Result<bool, sqlx::Error> {
    if !repo::soft_delete(&mut *db, id).await? {
        return Ok(false);
    }
    repo::invalidate_courses_for_video(db, id).await?;
    crate::recordings::repo::soft_delete_for_video(&mut *db, id).await?;
    crate::playback::repo::end_all_for_video(&mut *db, id, "video_deleted").await?;
    Ok(true)
}

/// Removes storage for deleted videos. Unreferenced rows are deleted; rows used by lesson history
/// remain as completed tombstones. A live transcode job delays either finalisation path.
pub async fn purge_deleted(state: &AppState) -> Result<usize, ApiError> {
    let mut purged = 0;
    for (id, source_key, upload_id) in repo::purgeable(&state.db, 50).await? {
        let removed = async {
            if let Some(upload_id) = upload_id {
                state.store.abort_multipart(&source_key, &upload_id).await?;
            }
            state.store.delete_prefix(&format!("videos/{id}/")).await?;
            state.store.delete(&source_key).await
        }
        .await;
        if let Err(err) = removed {
            tracing::error!(error = ?err, video_id = %id, "could not remove a deleted video's files");
            continue;
        }
        if repo::delete_purged(&state.db, id).await? {
            purged += 1;
        }
    }
    Ok(purged)
}

/// Deletes original uploads once they are past the retention period. They are never served and
/// are by far the largest objects, so keeping them forever would be the main storage cost.
pub async fn purge_old_sources(state: &AppState) -> Result<usize, ApiError> {
    let days = i32::try_from(state.config.source_retention_days).unwrap_or(i32::MAX);
    let mut purged = 0;
    for (id, _) in repo::sources_past_retention(&state.db, days, 50).await? {
        let mut tx = state.db.begin().await?;
        let Some(source_key) = repo::lock_expired_source(&mut tx, id, days).await? else {
            continue;
        };
        if let Err(err) = state.store.delete(&source_key).await {
            tracing::error!(error = ?err, video_id = %id, "could not remove an old source upload");
            continue;
        }
        repo::mark_source_purged(&mut *tx, id).await?;
        tx.commit().await?;
        purged += 1;
    }
    Ok(purged)
}

/// Cleans up uploads nobody finished: storage keeps (and bills for) uploaded parts until the
/// multipart upload is aborted.
pub async fn abandon_stale_uploads(state: &AppState) -> Result<usize, ApiError> {
    let stale = repo::stale_uploads(&state.db, STALE_UPLOAD_HOURS, 50).await?;
    let mut cleaned = 0;
    for video in stale {
        match discard_upload(state, &video).await {
            Ok(true) => cleaned += 1,
            Ok(false) => {}
            Err(err) => {
                tracing::error!(error = ?err, video_id = %video.id, "could not abort stale upload");
            }
        }
    }
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::videos::plan::MIB;
    use zeno_core::storage::PartInfo;

    fn part(number: u16, size: u64) -> PartInfo {
        PartInfo {
            number,
            size,
            etag: format!("\"etag{number}\""),
        }
    }

    #[test]
    fn parts_of_the_wrong_size_count_as_missing_so_they_get_redone() {
        let plan = PartPlan::new(40 * MIB);
        assert_eq!(plan.count, 3);
        let held = [part(1, 16 * MIB), part(2, 16 * MIB - 1), part(3, 8 * MIB)];
        let (uploaded, missing) = split_parts(&plan, &held);
        assert_eq!((uploaded, missing), (vec![1, 3], vec![2]));
    }

    #[test]
    fn nothing_held_means_everything_is_missing() {
        let plan = PartPlan::new(1);
        assert_eq!(split_parts(&plan, &[]), (vec![], vec![1]));
    }

    #[test]
    fn storage_keys_never_contain_user_input() {
        let id = Uuid::nil();
        assert_eq!(
            source_key(id),
            "uploads/00000000-0000-0000-0000-000000000000/source"
        );
    }
}
