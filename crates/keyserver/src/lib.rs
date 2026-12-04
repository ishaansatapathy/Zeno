//! Key delivery: the only place a video's AES-128 content key ever leaves the system.
//!
//! `GET /v1/keys/:video_id?t=<playback token>` answers the 16 raw key bytes when, and only when:
//! the token's signature is good and it has not expired; it was issued for this video; the
//! playback session it names is still open, unexpired and belongs to the token's user; the video
//! is ready and not deleted; and the session has not already fetched the key an unreasonable
//! number of times. Every refusal looks the same from outside.
//!
//! A video made after keys were rotated (`video_keys.rotation_secs` set) is locked in periods, each with a key
//! derived from the content key (`zeno_core::segment_keys`): the request names the period (`k`), and the
//! content key itself is never given out for such a video. A viewing that ends stops getting keys at the next
//! one it asks for, which is how a revoke reaches a player that already holds the playlist. A video made
//! before has one key and no `k`.
//!
//! A request from a browser page on any origin but the web app's is refused outright, which is
//! the "domain lock": a key URL copied into a player on another site does not work there.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{ConnectInfo, MatchedPath, Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{from_fn, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use tokio::sync::Mutex;
use uuid::Uuid;
use zeno_core::config::{parse_or, required, ConfigError, Environment};
use zeno_core::keyvault::KeyVault;
use zeno_core::playback::PlaybackSigner;
use zeno_core::segment_keys::{last_period, period_key, KeyRef};

/// A player fetches the key once per rendition it plays, and again after errors or seeks into a
/// fresh variant; far more than this from one session is somebody harvesting.
pub const MAX_KEY_FETCHES_PER_SESSION: i32 = 60;
/// A rotated video is asked for a key about every period of video, for each rendition played (up to seven,
/// audio included), so its allowance grows with its length: this much for each period.
const KEY_FETCHES_PER_PERIOD: i32 = 7;

/// How many keys one viewing may ask for before it is somebody harvesting.
pub fn fetch_cap(rotation_secs: Option<i32>, duration_secs: Option<i32>) -> i32 {
    match rotation_secs {
        None => MAX_KEY_FETCHES_PER_SESSION,
        Some(rotation) => {
            let periods = i64::from(last_period(duration_secs.unwrap_or(0), rotation)) + 1;
            let cap = i64::from(MAX_KEY_FETCHES_PER_SESSION)
                + periods * i64::from(KEY_FETCHES_PER_PERIOD);
            i32::try_from(cap).unwrap_or(i32::MAX)
        }
    }
}
const MINUTE: Duration = Duration::from_secs(60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const VIDEO_MISMATCH_NOTICE_AT: u64 = 5;

pub struct KeyServerConfig {
    pub env: Environment,
    pub database_url: String,
    pub redis_url: String,
    pub bind_addr: SocketAddr,
    pub trusted_proxy_hops: usize,
    pub ip_limit_per_minute: u64,
    pub user_limit_per_day: u64,
    /// Origin of the web app (`CLIENT_URL`), the only browser origin allowed to fetch keys.
    pub client_origin: String,
    pub vault: KeyVault,
    pub tokens: PlaybackSigner,
}

impl KeyServerConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        let bind_addr = parse_or("KEYSERVER_BIND_ADDR", "0.0.0.0:8081".to_owned())?
            .parse()
            .map_err(|e: std::net::AddrParseError| ConfigError::Invalid {
                name: "KEYSERVER_BIND_ADDR",
                reason: e.to_string(),
            })?;
        let ip_limit_per_minute = parse_or("KEY_IP_LIMIT_PER_MINUTE", 600u64)?;
        let user_limit_per_day = parse_or("KEY_USER_LIMIT_PER_DAY", 5_000u64)?;
        if ip_limit_per_minute == 0 || user_limit_per_day == 0 {
            return Err(ConfigError::Invalid {
                name: "KEY_IP_LIMIT_PER_MINUTE",
                reason: "key delivery limits must be at least 1".into(),
            });
        }
        Ok(Self {
            env: parse_or("APP_ENV", Environment::Development)?,
            database_url: required("DATABASE_URL")?,
            redis_url: required("REDIS_URL")?,
            bind_addr,
            trusted_proxy_hops: parse_or("TRUSTED_PROXY_HOPS", 0usize)?,
            ip_limit_per_minute,
            user_limit_per_day,
            client_origin: origin_of(&required("CLIENT_URL")?)?,
            vault: KeyVault::from_env()?,
            tokens: PlaybackSigner::from_env()?,
        })
    }
}

const INCR_WITH_WINDOW: &str = r#"
local count = redis.call('INCR', KEYS[1])
if count == 1 then redis.call('PEXPIRE', KEYS[1], ARGV[1]) end
local ttl = redis.call('PTTL', KEYS[1])
return {count, ttl}
"#;

#[derive(Clone)]
pub struct KeyLimiter {
    backend: Arc<LimiterBackend>,
    ip_limit: u64,
    user_limit: u64,
}

enum LimiterBackend {
    Redis {
        conn: Box<redis::aio::ConnectionManager>,
        script: redis::Script,
    },
    Memory(Mutex<HashMap<String, (u64, Instant)>>),
}

enum LimitError {
    Exceeded(u64),
    Unavailable(anyhow::Error),
}

impl KeyLimiter {
    pub fn redis(conn: redis::aio::ConnectionManager, ip_limit: u64, user_limit: u64) -> Self {
        Self {
            backend: Arc::new(LimiterBackend::Redis {
                conn: Box::new(conn),
                script: redis::Script::new(INCR_WITH_WINDOW),
            }),
            ip_limit,
            user_limit,
        }
    }

    pub fn memory(ip_limit: u64, user_limit: u64) -> Self {
        Self {
            backend: Arc::new(LimiterBackend::Memory(Mutex::new(HashMap::new()))),
            ip_limit,
            user_limit,
        }
    }

    async fn ip(&self, ip: Option<IpAddr>) -> Result<(), LimitError> {
        self.hit(
            &format!("key:ip:{}", limit_bucket(ip)),
            self.ip_limit,
            MINUTE,
        )
        .await
    }

    async fn user(&self, user: Uuid) -> Result<(), LimitError> {
        self.hit(&format!("key:user:{user}"), self.user_limit, DAY)
            .await
    }

    async fn hit(&self, key: &str, limit: u64, window: Duration) -> Result<(), LimitError> {
        let (count, ttl_ms) = self.increment(key, window).await?;
        if count > limit {
            return Err(LimitError::Exceeded(
                u64::try_from(ttl_ms).unwrap_or(1).div_ceil(1_000).max(1),
            ));
        }
        Ok(())
    }

    async fn increment(&self, key: &str, window: Duration) -> Result<(u64, i64), LimitError> {
        Ok(match self.backend.as_ref() {
            LimiterBackend::Redis { conn, script } => {
                let mut conn = conn.as_ref().clone();
                script
                    .key(format!("zeno:limit:{key}"))
                    .arg(u64::try_from(window.as_millis()).unwrap_or(u64::MAX))
                    .invoke_async::<(u64, i64)>(&mut conn)
                    .await
                    .map_err(|err| LimitError::Unavailable(err.into()))?
            }
            LimiterBackend::Memory(entries) => {
                let now = Instant::now();
                let mut entries = entries.lock().await;
                let entry = entries.entry(key.to_owned()).or_insert((0, now + window));
                if entry.1 <= now {
                    *entry = (0, now + window);
                }
                entry.0 = entry.0.saturating_add(1);
                let ttl = entry.1.saturating_duration_since(now).as_millis();
                (entry.0, i64::try_from(ttl).unwrap_or(i64::MAX))
            }
        })
    }

    async fn note_video_mismatch(&self, session: Uuid, video: Uuid) {
        if let Ok((VIDEO_MISMATCH_NOTICE_AT, _)) = self
            .increment(&format!("key:anomaly:video_mismatch:{session}"), MINUTE)
            .await
        {
            tracing::warn!(signal = "key_video_mismatch", session_id = %session, video_id = %video,
                count = VIDEO_MISMATCH_NOTICE_AT, "signed key requests repeatedly named a different video");
        }
    }
}

fn limit_bucket(ip: Option<IpAddr>) -> String {
    match ip {
        None => "unknown".into(),
        Some(IpAddr::V4(ip)) => ip.to_string(),
        Some(IpAddr::V6(ip)) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return v4.to_string();
            }
            let s = ip.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
    }
}

fn client_ip(headers: &HeaderMap, peer: Option<IpAddr>, trusted_hops: usize) -> Option<IpAddr> {
    if trusted_hops == 0 {
        return peer;
    }
    let chain: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .collect();
    if chain.len() < trusted_hops {
        return peer;
    }
    chain[chain.len() - trusted_hops].parse().ok().or(peer)
}

fn origin_of(raw: &str) -> Result<String, ConfigError> {
    let url = url::Url::parse(raw.trim()).map_err(|e| ConfigError::Invalid {
        name: "CLIENT_URL",
        reason: e.to_string(),
    })?;
    Ok(url.origin().ascii_serialization())
}

#[derive(Clone)]
pub struct KeyServer {
    pub db: PgPool,
    pub vault: KeyVault,
    pub tokens: PlaybackSigner,
    pub client_origin: HeaderValue,
    pub limiter: KeyLimiter,
    pub trusted_proxy_hops: usize,
}

impl KeyServer {
    pub fn new(db: PgPool, config: &KeyServerConfig, limiter: KeyLimiter) -> anyhow::Result<Self> {
        Ok(Self {
            db,
            vault: config.vault.clone(),
            tokens: config.tokens.clone(),
            client_origin: HeaderValue::from_str(&config.client_origin)?,
            limiter,
            trusted_proxy_hops: config.trusted_proxy_hops,
        })
    }
}

pub fn router(state: KeyServer) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/v1/keys/:video_id", get(key))
        .layer(from_fn(record))
        .with_state(state)
}

/// Counts every key request by how it ended, and how long it took. The status is the whole story a dashboard needs:
/// 200 handed out, 403 denied, 429 limited, 503 the check could not be made. No video, session or address is a label.
async fn record(request: Request, next: Next) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_owned(), |path| path.as_str().to_owned());
    let started = Instant::now();
    let response = next.run(request).await;
    metrics::counter!("key_requests_total", "route" => route.clone(), "status" => response.status().as_u16().to_string()).increment(1);
    metrics::histogram!("key_request_duration_seconds", "route" => route)
        .record(started.elapsed().as_secs_f64());
    response
}

#[derive(Deserialize)]
struct KeyQuery {
    t: Option<String>,
    /// The period whose key is wanted, for a video whose keys are rotated.
    k: Option<String>,
}

/// `Ok(None)` when no period was asked for; `Err` for anything that is not a plain number.
fn requested_period(k: Option<&str>) -> Result<Option<u32>, ()> {
    let Some(k) = k else { return Ok(None) };
    match KeyRef::from_placeholder(&format!(
        "{}/{k}",
        zeno_core::segment_keys::KEY_URI_PLACEHOLDER
    )) {
        Some(KeyRef::Period(period)) => Ok(Some(period)),
        _ => Err(()),
    }
}

fn refuse(status: StatusCode, code: &'static str) -> Response {
    (
        status,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        Json(json!({ "error": { "code": code, "message": "Playback is not allowed." } })),
    )
        .into_response()
}

fn limited(retry_after: u64) -> Response {
    let mut response = refuse(StatusCode::TOO_MANY_REQUESTS, "too_many_key_requests");
    if let Ok(value) = HeaderValue::from_str(&retry_after.to_string()) {
        response.headers_mut().insert(header::RETRY_AFTER, value);
    }
    response
}

fn unavailable(err: anyhow::Error) -> Response {
    tracing::error!(error = ?err, "key rate limiter unavailable; failing closed");
    refuse(StatusCode::SERVICE_UNAVAILABLE, "unavailable")
}

fn denied() -> Response {
    refuse(StatusCode::FORBIDDEN, "key_denied")
}

#[derive(sqlx::FromRow)]
struct Granted {
    key_fetches: i32,
    wrapped_key: Vec<u8>,
    period_valid: bool,
    exhausted: bool,
    retry_secs: i64,
}

/// Every answer to the web app's own pages (a refusal as much as a key) says that page may read it. Without
/// that the browser hides a refusal from the player, which sees a network error instead of "no", and keeps
/// retrying for half a minute before it stops: a revoked viewing would end that much later. Nothing is
/// given to any other origin: it is only the one the key server already answers.
async fn key(
    State(state): State<KeyServer>,
    connect: Option<ConnectInfo<SocketAddr>>,
    path: Path<String>,
    query: Query<KeyQuery>,
    headers: HeaderMap,
) -> Response {
    let from_the_web_app = headers
        .get(header::ORIGIN)
        .is_some_and(|origin| origin == state.client_origin);
    let client_origin = state.client_origin.clone();
    let mut response = key_answer(State(state), connect, path, query, headers).await;
    if from_the_web_app {
        let headers = response.headers_mut();
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, client_origin);
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    response
}

async fn key_answer(
    State(state): State<KeyServer>,
    connect: Option<ConnectInfo<SocketAddr>>,
    Path(video_id): Path<String>,
    Query(query): Query<KeyQuery>,
    headers: HeaderMap,
) -> Response {
    let ip = client_ip(
        &headers,
        connect.map(|ConnectInfo(addr)| addr.ip()),
        state.trusted_proxy_hops,
    );
    match state.limiter.ip(ip).await {
        Ok(()) => {}
        Err(LimitError::Exceeded(retry)) => return limited(retry),
        Err(LimitError::Unavailable(err)) => return unavailable(err),
    }
    // Domain lock. Requests without an Origin (native players, the HLS stack in Safari) carry on
    // to the token checks.
    let origin = headers.get(header::ORIGIN);
    if origin.is_some_and(|o| o != state.client_origin) {
        tracing::info!(origin = ?origin, "key request from a foreign origin");
        return denied();
    }
    let (Ok(video_id), Some(token)) = (Uuid::parse_str(&video_id), query.t) else {
        return denied();
    };
    let Ok(period) = requested_period(query.k.as_deref()) else {
        return denied();
    };
    let claims = match state.tokens.verify(&token, Utc::now()) {
        Ok(claims) if claims.video_id == video_id => claims,
        Ok(claims) => {
            state
                .limiter
                .note_video_mismatch(claims.session_id, claims.video_id)
                .await;
            return denied();
        }
        Err(err) => {
            tracing::debug!(%err, %video_id, "key token refused");
            return denied();
        }
    };
    // A signed-in viewer is limited as themselves. A share-link viewer has no account to count
    // against (every anonymous viewer would otherwise share one budget), so the session is their
    // own bucket; the per-address limit above and the per-session cap below do the rest.
    match state
        .limiter
        .user(claims.account().unwrap_or(claims.session_id))
        .await
    {
        Ok(()) => {}
        Err(LimitError::Exceeded(retry)) => return limited(retry),
        Err(LimitError::Unavailable(err)) => return unavailable(err),
    }

    let granted: Option<Granted> = match sqlx::query_as(
        "with candidate as materialized ( \
             select s.id, k.wrapped_key, k.rotation_secs, s.key_fetches, s.expires_at, v.duration_seconds, \
                    ((greatest(v.duration_seconds,0)::bigint+1)/greatest(k.rotation_secs,1)) as last_period, case \
                 when s.expires_at <= clock_timestamp() then 'expired' \
                 when v.deleted_at is not null then 'video_deleted' \
                 when v.status <> 'ready' then 'access_revoked' \
                 else playback_access_state(s.user_id, s.video_id, s.share_link_id) \
             end as access_state \
             from playback_sessions s \
             join videos v on v.id=s.video_id \
             join video_keys k on k.video_id=s.video_id \
             where s.id=$1 and s.user_id is not distinct from $2 and s.video_id=$3 and s.ended_at is null \
             for no key update of s \
         ), checked as materialized ( \
             select c.*, (c.key_fetches >= least(2147483647, $4::bigint+ \
                        case when c.rotation_secs is null then 0 else (c.last_period+1)*$5::bigint end)) as exhausted, \
                    ((c.rotation_secs is null and $6::bigint is null) or \
                     (c.rotation_secs is not null and $6 is not null and \
                      (c.duration_seconds is null or $6<=c.last_period))) as period_valid \
             from candidate c \
         ), ended as ( \
             update playback_sessions s set ended_at=now(), end_reason=c.access_state \
             from candidate c where s.id=c.id and c.access_state <> 'allowed' \
         ), charged as ( \
             update playback_sessions s set last_seen_at=clock_timestamp(), key_fetches=s.key_fetches+1 \
             from checked c where s.id=c.id and c.access_state='allowed' and c.period_valid and not c.exhausted \
         ) \
         select key_fetches,wrapped_key,period_valid,exhausted, \
                greatest(1,ceil(extract(epoch from expires_at-clock_timestamp())))::bigint as retry_secs \
         from checked where access_state='allowed'",
    )
    .bind(claims.session_id)
    .bind(claims.account())
    .bind(video_id)
    .bind(i64::from(MAX_KEY_FETCHES_PER_SESSION))
    .bind(i64::from(KEY_FETCHES_PER_PERIOD))
    .bind(period.map(i64::from))
    .fetch_optional(&state.db)
    .await
    {
        Ok(granted) => granted,
        Err(err) => {
            tracing::error!(error = ?err, "key lookup failed");
            return refuse(StatusCode::SERVICE_UNAVAILABLE, "unavailable");
        }
    };
    let Some(granted) = granted else {
        tracing::debug!(session_id = %claims.session_id, %video_id, "no open session for key request");
        return denied();
    };
    if !granted.period_valid {
        tracing::debug!(session_id = %claims.session_id, %video_id, ?period, "key request for a period the video does not have");
        return denied();
    }
    if granted.exhausted {
        tracing::warn!(signal = "key_session_budget", session_id = %claims.session_id, %video_id, fetches = granted.key_fetches, "key fetch limit hit");
        return limited(granted.retry_secs as u64);
    }
    let content_key = match state.vault.open(video_id, &granted.wrapped_key) {
        Ok(key) => key,
        Err(err) => {
            // The stored key does not open under this secret: misconfiguration, not the viewer.
            tracing::error!(%err, %video_id, "stored content key could not be unwrapped");
            return refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal_error");
        }
    };
    // A rotated video is only ever given a period's key, and an older one only its whole key: asking the
    // wrong way round is a player (or a person) that does not know what it is playing.
    let key = period.map_or(content_key, |period| {
        period_key(&content_key, video_id, period)
    });

    let mut response = (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/octet-stream"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-store, private"),
            ),
            (
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            ),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
            (header::VARY, HeaderValue::from_static("Origin")),
        ],
        key.to_vec(),
    )
        .into_response();
    if origin.is_some() {
        response.headers_mut().insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            state.client_origin.clone(),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn key_requests_are_counted_by_route_template_and_status_and_never_by_video() {
        use axum::body::Body;
        use tower::ServiceExt;
        zeno_core::metrics::install("keyserver");
        let app = Router::new()
            .route(
                "/v1/keys/:video_id",
                get(|| async { StatusCode::FORBIDDEN }),
            )
            .layer(from_fn(record));
        let video = uuid::Uuid::new_v4();
        let res = app
            .oneshot(
                axum::http::Request::builder()
                    .uri(format!("/v1/keys/{video}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);

        let page = zeno_core::metrics::render().unwrap();
        assert!(
            page.lines()
                .any(|line| line.starts_with("key_requests_total{")
                    && line.contains("route=\"/v1/keys/:video_id\"")
                    && line.contains("status=\"403\"")),
            "{page}"
        );
        assert!(page.contains("key_request_duration_seconds_bucket{"));
        assert!(
            !page.contains(&video.to_string()),
            "a video id is never a label"
        );
    }

    #[test]
    fn proxy_addresses_are_only_trusted_when_configured() {
        let peer: IpAddr = "10.0.0.1".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert("x-forwarded-for", "6.6.6.6, 1.2.3.4".parse().unwrap());
        assert_eq!(client_ip(&headers, Some(peer), 0), Some(peer));
        assert_eq!(
            client_ip(&headers, Some(peer), 1),
            Some("1.2.3.4".parse().unwrap())
        );
        assert_eq!(
            limit_bucket(Some("2001:db8:1:2::1".parse().unwrap())),
            "2001:db8:1:2::/64"
        );
    }

    /// CI supplies Redis; local runs without it still exercise the same policy through memory.
    #[tokio::test]
    async fn redis_limiter_uses_shared_expiring_counters() {
        let Ok(url) = std::env::var("TEST_REDIS_URL") else {
            eprintln!("skipped: TEST_REDIS_URL not set");
            return;
        };
        let client = redis::Client::open(url).unwrap();
        let conn = redis::aio::ConnectionManager::new(client).await.unwrap();
        let limiter = KeyLimiter::redis(conn, 2, 2);
        let ip: IpAddr = format!("10.{}.{}.{}", rand_byte(), rand_byte(), rand_byte())
            .parse()
            .unwrap();
        assert!(limiter.ip(Some(ip)).await.is_ok());
        assert!(limiter.ip(Some(ip)).await.is_ok());
        assert!(matches!(
            limiter.ip(Some(ip)).await,
            Err(LimitError::Exceeded(_))
        ));
    }

    fn rand_byte() -> u8 {
        let bytes = Uuid::new_v4();
        bytes.as_bytes()[0].max(1)
    }
}
