//! Bounded, best-effort playback observations. They never keep a viewing alive.

use std::collections::HashSet;

use chrono::{DateTime, NaiveDate, Utc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::error::{ApiError, FieldError};
use crate::ratelimit::{self, policies};
use crate::state::AppState;

pub const BODY_LIMIT: usize = 8 * 1024;
const MAX_BATCH: usize = 24;
const MAX_SEQ: u16 = 8191;
const MAX_RATE: i64 = 2;

#[derive(Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    PlayStart,
    FirstFrame,
    RebufferStart,
    RebufferEnd,
    QualityChange,
    Error,
    Seek,
    WatchTime,
    Ended,
}

impl EventKind {
    fn name(self) -> &'static str {
        match self {
            Self::PlayStart => "play_start",
            Self::FirstFrame => "first_frame",
            Self::RebufferStart => "rebuffer_start",
            Self::RebufferEnd => "rebuffer_end",
            Self::QualityChange => "quality_change",
            Self::Error => "error",
            Self::Seek => "seek",
            Self::WatchTime => "watch_time",
            Self::Ended => "ended",
        }
    }

    fn valid_value(self, value: Option<i32>) -> bool {
        match self {
            Self::PlayStart | Self::RebufferStart | Self::Ended => value.is_none(),
            Self::FirstFrame | Self::RebufferEnd => {
                value.is_some_and(|v| (0..=120_000).contains(&v))
            }
            Self::QualityChange => value.is_some_and(|v| (1..=4320).contains(&v)),
            Self::Error => value.is_some_and(|v| (1..=4).contains(&v)),
            Self::Seek => value.is_some_and(|v| (0..=86_400).contains(&v)),
            Self::WatchTime => value.is_some_and(|v| (1..=40_000).contains(&v)),
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaybackEvent {
    /// Sequence number scoped to this viewing. Retries reuse it.
    #[schema(maximum = 8191)]
    seq: u16,
    kind: EventKind,
    /// Milliseconds for first frame, rebuffer duration and watched media, height for quality,
    /// destination seconds for seek, or a small numeric error category. Omit for markers.
    value: Option<i32>,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaybackEventBatch {
    /// The playback token from the playlist URL. Sent in the body for pagehide beacons.
    #[schema(format = Password, max_length = 2048)]
    token: String,
    #[schema(min_items = 1, max_items = 24)]
    events: Vec<PlaybackEvent>,
}

#[derive(sqlx::FromRow)]
struct Viewing {
    video_id: Uuid,
    started_at: DateTime<Utc>,
    stopped_at: Option<DateTime<Utc>>,
    telemetry_watch_ms: i64,
}

fn denied() -> ApiError {
    ApiError::forbidden(
        "playback_denied",
        "This playback session cannot accept events.",
    )
}

fn validate(events: &[PlaybackEvent]) -> Result<(), ApiError> {
    let mut seen = HashSet::new();
    if events.is_empty()
        || events.len() > MAX_BATCH
        || events.iter().any(|event| {
            event.seq > MAX_SEQ || !seen.insert(event.seq) || !event.kind.valid_value(event.value)
        })
    {
        return Err(ApiError::validation(vec![FieldError::new(
            "events",
            "Send 1 to 24 events with distinct sequence numbers and valid measurements.",
        )]));
    }
    Ok(())
}

pub async fn ingest(
    state: &AppState,
    session_id: Uuid,
    mut batch: PlaybackEventBatch,
) -> Result<(), ApiError> {
    if batch.token.is_empty() || batch.token.len() > 2048 {
        return Err(denied());
    }
    let claims = state
        .config
        .playback
        .verify(&batch.token, Utc::now())
        .map_err(|_| denied())?;
    if claims.session_id != session_id {
        return Err(denied());
    }
    validate(&batch.events)?;
    ratelimit::enforce(state, &policies::PLAY_EVENTS, &session_id.to_string()).await?;

    let mut tx = state.db.begin().await?;
    let viewing: Viewing = sqlx::query_as(
        "select s.video_id, s.started_at, s.ended_at as stopped_at, s.telemetry_watch_ms \
         from playback_sessions s join videos v on v.id=s.video_id \
         where s.id=$1 and s.user_id is not distinct from $2 and s.video_id=$3 \
           and s.expires_at>now() and v.deleted_at is null and v.status='ready' \
           and (s.ended_at is null or (s.end_reason='stopped' and s.ended_at>now()-interval '30 seconds')) \
           and playback_access_state(s.user_id,s.video_id,s.share_link_id)='allowed' \
         for no key update of s",
    )
    .bind(session_id)
    .bind(claims.account())
    .bind(claims.video_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(denied)?;
    // A recorded withdrawal stops optional QoE events while the session remains valid for
    // access, progress and security. Unset choices retain the existing operational baseline.
    if let Some(account) = claims.account() {
        let allowed: Option<bool> = sqlx::query_scalar(
            "select analytics from consents where user_id=$1 order by id desc limit 1",
        )
        .bind(account)
        .fetch_optional(&mut *tx)
        .await?;
        if allowed == Some(false) {
            return Ok(());
        }
    }
    batch.events.sort_unstable_by_key(|event| event.seq);
    let now: DateTime<Utc> = sqlx::query_scalar("select clock_timestamp()")
        .fetch_one(&mut *tx)
        .await?;
    let elapsed = viewing
        .stopped_at
        .unwrap_or(now)
        .signed_duration_since(viewing.started_at);
    let remaining = elapsed
        .num_milliseconds()
        .max(0)
        .saturating_mul(MAX_RATE)
        .saturating_sub(viewing.telemetry_watch_ms)
        .max(0);
    let viewer_key = match claims.account() {
        Some(account) => Sha256::digest(format!("qoe-account:{account}").as_bytes()),
        None => Sha256::digest(format!("qoe-session:{session_id}").as_bytes()),
    };
    let credited = PostgresEventSink::write(
        &mut tx,
        viewing.started_at.date_naive(),
        session_id,
        viewing.video_id,
        viewer_key.as_slice(),
        batch.events,
        remaining,
    )
    .await?;
    if credited > 0 {
        sqlx::query(
            "update playback_sessions set telemetry_watch_ms=telemetry_watch_ms+$2 where id=$1",
        )
        .bind(session_id)
        .bind(credited)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The playback session is locked by the caller. Returns the watch time newly accepted.
trait EventSink {
    async fn write(
        db: &mut PgConnection,
        day: NaiveDate,
        session_id: Uuid,
        video_id: Uuid,
        viewer_key: &[u8],
        events: Vec<PlaybackEvent>,
        remaining: i64,
    ) -> Result<i64, sqlx::Error>;
}

struct PostgresEventSink;

impl EventSink for PostgresEventSink {
    async fn write(
        db: &mut PgConnection,
        day: NaiveDate,
        session_id: Uuid,
        video_id: Uuid,
        viewer_key: &[u8],
        mut events: Vec<PlaybackEvent>,
        mut remaining: i64,
    ) -> Result<i64, sqlx::Error> {
        let seqs: Vec<i32> = events.iter().map(|event| i32::from(event.seq)).collect();
        let present: HashSet<i32> = sqlx::query_scalar(
            "select seq from playback_events where session_day=$1 and session_id=$2 and seq=any($3)",
        )
        .bind(day)
        .bind(session_id)
        .bind(&seqs)
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .collect();
        events.retain(|event| !present.contains(&i32::from(event.seq)));
        if events.is_empty() {
            return Ok(0);
        }
        let mut credited = 0;
        let mut insert = QueryBuilder::<Postgres>::new(
            "insert into playback_events (session_day,session_id,video_id,qoe_viewer_key,seq,kind,value) ",
        );
        insert.push_values(events, |mut row, event| {
            let value = if matches!(event.kind, EventKind::WatchTime) {
                let accepted = i64::from(event.value.unwrap_or_default()).min(remaining);
                remaining -= accepted;
                credited += accepted;
                Some(accepted as i32)
            } else {
                event.value
            };
            row.push_bind(day)
                .push_bind(session_id)
                .push_bind(video_id)
                .push_bind(viewer_key)
                .push_bind(i32::from(event.seq))
                .push_bind(event.kind.name())
                .push_bind(value);
        });
        insert.build().execute(db).await?;
        Ok(credited)
    }
}

pub async fn maintain_partitions(db: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("select maintain_playback_event_partitions((now() at time zone 'UTC')::date)")
        .execute(db)
        .await?;
    Ok(())
}
