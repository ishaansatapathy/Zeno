//! Key delivery against a real Postgres: every way a request can be wrong is refused, and the
//! one right way returns the key that was sealed for the video.

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use http_body_util::BodyExt;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;
use zeno_core::keyvault::KeyVault;
use zeno_core::playback::{PlaybackClaims, PlaybackSigner, ANONYMOUS_VIEWER};
use zeno_core::segment_keys::period_key;
use zeno_keyserver::{fetch_cap, router, KeyLimiter, KeyServer, MAX_KEY_FETCHES_PER_SESSION};

const ORIGIN: &str = "http://localhost:3000";
const KEY: [u8; 16] = *b"sixteen byte key";

macro_rules! db_test {
    ($(#[$meta:meta])* async fn $name:ident($pool:ident: PgPool) $body:block) => {
        #[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
        $(#[$meta])*
        async fn $name($pool: PgPool) $body
    };
}

fn vault() -> KeyVault {
    KeyVault::from_secret(
        &base64::engine::general_purpose::STANDARD.encode(*b"0123456789abcdef0123456789ABCDEF"),
    )
    .unwrap()
}

fn signer() -> PlaybackSigner {
    PlaybackSigner::new("playback-secret-for-tests-only-0123456789").unwrap()
}

fn app(pool: PgPool) -> Router {
    router(KeyServer {
        db: pool,
        vault: vault(),
        tokens: signer(),
        client_origin: ORIGIN.parse().unwrap(),
        limiter: KeyLimiter::memory(10_000, 10_000),
        trusted_proxy_hops: 0,
    })
}

fn limited_app(pool: PgPool, ip_limit: u64, user_limit: u64) -> Router {
    router(KeyServer {
        db: pool,
        vault: vault(),
        tokens: signer(),
        client_origin: ORIGIN.parse().unwrap(),
        limiter: KeyLimiter::memory(ip_limit, user_limit),
        trusted_proxy_hops: 1,
    })
}

struct Seeded {
    user: Uuid,
    video: Uuid,
    session: Uuid,
    expires_at: DateTime<Utc>,
}

impl Seeded {
    fn claims(&self) -> PlaybackClaims {
        PlaybackClaims {
            session_id: self.session,
            video_id: self.video,
            user_id: self.user,
            expires_at: self.expires_at,
        }
    }

    fn token(&self) -> String {
        signer().sign(&self.claims())
    }

    fn url(&self) -> String {
        format!("/v1/keys/{}?t={}", self.video, self.token())
    }
}

async fn seed_video(pool: &PgPool, owner: Uuid, key: &[u8; 16]) -> Uuid {
    let video = Uuid::new_v4();
    sqlx::query(
        "insert into videos (id, owner_id, original_filename, content_type, size_bytes, part_size, source_key, status) \
         values ($1, $2, 'a.mp4', 'video/mp4', 10, 5242880, 'uploads/x/source', 'ready')",
    )
    .bind(video)
    .bind(owner)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("insert into video_keys (video_id, wrapped_key) values ($1, $2)")
        .bind(video)
        .bind(vault().seal(video, key).unwrap())
        .execute(pool)
        .await
        .unwrap();
    video
}

async fn seed_session(pool: &PgPool, user: Uuid, video: Uuid) -> Seeded {
    let session = Uuid::new_v4();
    let expires_at =
        DateTime::from_timestamp((Utc::now() + Duration::hours(2)).timestamp(), 0).unwrap();
    sqlx::query(
        "insert into playback_sessions (id, user_id, video_id, expires_at) values ($1, $2, $3, $4)",
    )
    .bind(session)
    .bind(user)
    .bind(video)
    .bind(expires_at)
    .execute(pool)
    .await
    .unwrap();
    Seeded {
        user,
        video,
        session,
        expires_at,
    }
}

async fn seed(pool: &PgPool) -> Seeded {
    let user = Uuid::new_v4();
    sqlx::query("insert into users (id, name, email, password_hash, role) values ($1, 'Asha', $2, 'x', 'creator')")
        .bind(user)
        .bind(format!("{user}@x.in"))
        .execute(pool)
        .await
        .unwrap();
    let video = seed_video(pool, user, &KEY).await;
    seed_session(pool, user, video).await
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

async fn get(app: &Router, uri: &str, origin: Option<&str>) -> Reply {
    let mut request = Request::get(uri);
    if let Some(origin) = origin {
        request = request.header(header::ORIGIN, origin);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    Reply {
        status,
        headers,
        body,
    }
}

db_test! {
    async fn a_valid_request_gets_the_videos_key_and_nothing_may_cache_it(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed(&pool).await;
        let reply = get(&app, &s.url(), Some(ORIGIN)).await;
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(reply.body, KEY);
        assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store, private");
        assert_eq!(reply.headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(reply.headers[header::CONTENT_TYPE], "application/octet-stream");
        assert_eq!(reply.headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], ORIGIN);

        // Native players send no Origin; they are judged on the token alone.
        let native = get(&app, &s.url(), None).await;
        assert_eq!((native.status, native.body.as_slice()), (StatusCode::OK, &KEY[..]));
        assert!(native.headers.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());

        let fetches: i32 = sqlx::query_scalar("select key_fetches from playback_sessions where id = $1")
            .bind(s.session).fetch_one(&pool).await.unwrap();
        assert_eq!(fetches, 2);
    }
}

db_test! {
    async fn key_delivery_rechecks_student_enrollment_and_ends_revoked_sessions(pool: PgPool) {
        let app = app(pool.clone());
        let owner = Uuid::new_v4();
        let student = Uuid::new_v4();
        for (id, role) in [(owner, "creator"), (student, "student")] {
            sqlx::query(
                "insert into users (id, name, email, password_hash, role) \
                 values ($1,'Viewer',$2,'x',$3::user_role)",
            )
            .bind(id)
            .bind(format!("{id}@x.in"))
            .bind(role)
            .execute(&pool)
            .await
            .unwrap();
        }
        let video = seed_video(&pool, owner, &KEY).await;
        let course = Uuid::new_v4();
        sqlx::query(
            "insert into courses (id, creator_id, slug, title, description) \
             values ($1,$2,$3,'Key access course','Description')",
        )
        .bind(course)
        .bind(owner)
        .bind(format!("key-course-{}", &course.simple().to_string()[..8]))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "insert into lessons (course_id, position, video_id, title) \
             values ($1,1,$2,'Lesson')",
        )
        .bind(course)
        .bind(video)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "insert into enrollments (user_id, course_id, source, granted_by) \
             values ($1,$2,'grant',$3)",
        )
        .bind(student)
        .bind(course)
        .bind(owner)
        .execute(&pool)
        .await
        .unwrap();
        let session = seed_session(&pool, student, video).await;
        assert_eq!(get(&app, &session.url(), Some(ORIGIN)).await.status, StatusCode::OK);

        sqlx::query(
            "update enrollments set revoked_at=now(), revoke_reason='Refunded' \
             where user_id=$1 and course_id=$2",
        )
        .bind(student)
        .bind(course)
        .execute(&pool)
        .await
        .unwrap();
        assert_eq!(get(&app, &session.url(), Some(ORIGIN)).await.status, StatusCode::FORBIDDEN);
        let reason: String = sqlx::query_scalar(
            "select end_reason from playback_sessions where id=$1",
        )
        .bind(session.session)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(reason, "access_revoked");
    }
}

db_test! {
    async fn a_page_on_another_site_cannot_fetch_the_key_even_with_a_good_token(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed(&pool).await;
        for origin in ["https://pirate.example", "http://localhost:3001", "null", "http://localhost:3000.evil.com"] {
            let reply = get(&app, &s.url(), Some(origin)).await;
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "{origin}");
            assert!(reply.body.len() > 16 && !reply.body.windows(16).any(|w| w == KEY));
            assert!(reply.headers.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none(), "{origin} may not read even the refusal");
        }
    }
}

db_test! {
    async fn the_web_apps_page_can_read_a_refusal_so_its_player_stops_at_once(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed(&pool).await;
        rotate(&pool, s.video, 30, 100).await;
        sqlx::query("update playback_sessions set ended_at = now(), end_reason = 'access_revoked' where id = $1")
            .bind(s.session).execute(&pool).await.unwrap();
        for uri in [period_url(&s, "1"), format!("/v1/keys/{}?t=garbage", s.video)] {
            let reply = get(&app, &uri, Some(ORIGIN)).await;
            assert_eq!(reply.status, StatusCode::FORBIDDEN);
            assert_eq!(reply.headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], ORIGIN, "a refusal the page cannot read looks like a broken network");
            assert_eq!(reply.headers[header::VARY], "Origin");
        }
        // With no Origin (a native player) there is nothing to say.
        assert!(get(&app, &period_url(&s, "1"), None).await.headers.get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
    }
}

db_test! {
    async fn forged_expired_and_malformed_tokens_are_refused(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed(&pool).await;
        let other_secret = PlaybackSigner::new("someone-elses-secret-that-is-long-enough").unwrap();
        let mut expired = s.claims();
        expired.expires_at = Utc::now() - Duration::seconds(1);
        let mut tampered = s.token();
        let last = tampered.pop().unwrap();
        tampered.push(if last == 'A' { 'B' } else { 'A' });

        for token in [
            other_secret.sign(&s.claims()),
            signer().sign(&expired),
            tampered,
            String::new(),
            "v1.garbage.garbage".into(),
        ] {
            let reply = get(&app, &format!("/v1/keys/{}?t={token}", s.video), Some(ORIGIN)).await;
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "{token}");
        }
        assert_eq!(get(&app, &format!("/v1/keys/{}", s.video), Some(ORIGIN)).await.status, StatusCode::FORBIDDEN);
        assert_eq!(get(&app, &format!("/v1/keys/not-a-uuid?t={}", s.token()), Some(ORIGIN)).await.status, StatusCode::FORBIDDEN);
    }
}

db_test! {
    async fn a_token_only_opens_the_video_and_session_it_was_issued_for(pool: PgPool) {
        let app = app(pool.clone());
        let mine = seed(&pool).await;
        let theirs = seed(&pool).await;
        let my_second_video = seed_video(&pool, mine.user, b"another key 16b!").await;

        // My token, someone else's video in the path.
        let reply = get(&app, &format!("/v1/keys/{}?t={}", theirs.video, mine.token()), Some(ORIGIN)).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
        // My token, my other video.
        let reply = get(&app, &format!("/v1/keys/{my_second_video}?t={}", mine.token()), Some(ORIGIN)).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
        // A validly signed token naming their video but my session (or my user on their session).
        let mut mixed = mine.claims();
        mixed.video_id = theirs.video;
        let reply = get(&app, &format!("/v1/keys/{}?t={}", theirs.video, signer().sign(&mixed)), Some(ORIGIN)).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
        let mut borrowed = theirs.claims();
        borrowed.user_id = mine.user;
        let reply = get(&app, &format!("/v1/keys/{}?t={}", theirs.video, signer().sign(&borrowed)), Some(ORIGIN)).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
    }
}

db_test! {
    async fn ending_the_session_or_deleting_the_video_stops_key_delivery_at_once(pool: PgPool) {
        let app = app(pool.clone());
        let ended = seed(&pool).await;
        sqlx::query("update playback_sessions set ended_at = now(), end_reason = 'stopped' where id = $1")
            .bind(ended.session).execute(&pool).await.unwrap();
        assert_eq!(get(&app, &ended.url(), Some(ORIGIN)).await.status, StatusCode::FORBIDDEN);

        let lapsed = seed(&pool).await;
        // The token still says two hours, but the session's own expiry is what counts.
        sqlx::query("update playback_sessions set expires_at = now() - interval '1 second' where id = $1")
            .bind(lapsed.session).execute(&pool).await.unwrap();
        assert_eq!(get(&app, &lapsed.url(), Some(ORIGIN)).await.status, StatusCode::FORBIDDEN);

        let deleted = seed(&pool).await;
        sqlx::query("update videos set deleted_at = now() where id = $1")
            .bind(deleted.video).execute(&pool).await.unwrap();
        assert_eq!(get(&app, &deleted.url(), Some(ORIGIN)).await.status, StatusCode::FORBIDDEN);

        let failed = seed(&pool).await;
        sqlx::query("update videos set status = 'failed' where id = $1")
            .bind(failed.video).execute(&pool).await.unwrap();
        assert_eq!(get(&app, &failed.url(), Some(ORIGIN)).await.status, StatusCode::FORBIDDEN);
    }
}

db_test! {
    async fn a_session_that_keeps_fetching_the_key_is_cut_off(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed(&pool).await;
        sqlx::query("update playback_sessions set key_fetches = $2 where id = $1")
            .bind(s.session).bind(MAX_KEY_FETCHES_PER_SESSION - 1).execute(&pool).await.unwrap();
        assert_eq!(get(&app, &s.url(), Some(ORIGIN)).await.status, StatusCode::OK);
        let reply = get(&app, &s.url(), Some(ORIGIN)).await;
        assert_eq!(reply.status, StatusCode::TOO_MANY_REQUESTS);
        assert!(reply.headers[header::RETRY_AFTER].to_str().unwrap().parse::<i64>().unwrap() > 0);
        assert!(!reply.body.windows(16).any(|w| w == KEY));
        let (fetches, seen): (i32, DateTime<Utc>) = sqlx::query_as(
            "select key_fetches,last_seen_at from playback_sessions where id=$1"
        ).bind(s.session).fetch_one(&pool).await.unwrap();
        assert_eq!(fetches, MAX_KEY_FETCHES_PER_SESSION);
        assert_eq!(get(&app, &s.url(), Some(ORIGIN)).await.status, StatusCode::TOO_MANY_REQUESTS);
        let after: DateTime<Utc> = sqlx::query_scalar("select last_seen_at from playback_sessions where id=$1")
            .bind(s.session).fetch_one(&pool).await.unwrap();
        assert_eq!(seen, after);
    }
}

db_test! {
    async fn ip_and_user_rate_limits_return_retry_after(pool: PgPool) {
        let s = seed(&pool).await;
        let ip_limited = limited_app(pool.clone(), 1, 100);
        let first = get(&ip_limited, &s.url(), Some(ORIGIN)).await;
        assert_eq!(first.status, StatusCode::OK);
        let second = get(&ip_limited, &s.url(), Some(ORIGIN)).await;
        assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
        assert!(second.headers.get(header::RETRY_AFTER).is_some());

        let another = seed(&pool).await;
        let user_limited = limited_app(pool.clone(), 100, 1);
        assert_eq!(get(&user_limited, &another.url(), Some(ORIGIN)).await.status, StatusCode::OK);
        let denied = get(&user_limited, &another.url(), Some(ORIGIN)).await;
        assert_eq!(denied.status, StatusCode::TOO_MANY_REQUESTS);
        assert!(denied.headers.get(header::RETRY_AFTER).is_some());
    }
}

db_test! {
    async fn a_key_sealed_under_another_secret_is_an_error_not_a_leak(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed(&pool).await;
        let foreign = KeyVault::from_secret(&base64::engine::general_purpose::STANDARD.encode(*b"ZYXWVUTSRQPONMLKJIHGFEDCBA987654")).unwrap();
        sqlx::query("update video_keys set wrapped_key = $2 where video_id = $1")
            .bind(s.video).bind(foreign.seal(s.video, &KEY).unwrap()).execute(&pool).await.unwrap();
        let reply = get(&app, &s.url(), Some(ORIGIN)).await;
        assert_eq!(reply.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!reply.body.windows(16).any(|w| w == KEY));
    }
}

// ---- keys that change as the video plays -------------------------------------------------------------------

/// Makes the video one whose segments are locked in periods of `rotation` seconds, `duration` seconds long.
async fn rotate(pool: &PgPool, video: Uuid, rotation: i32, duration: i32) {
    sqlx::query("update video_keys set rotation_secs = $2 where video_id = $1")
        .bind(video)
        .bind(rotation)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update videos set duration_seconds = $2 where id = $1")
        .bind(video)
        .bind(duration)
        .execute(pool)
        .await
        .unwrap();
}

fn period_url(s: &Seeded, k: &str) -> String {
    format!("{}&k={k}", s.url())
}

db_test! {
    async fn a_rotated_video_gives_each_period_its_own_key_and_never_the_content_key(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed(&pool).await;
        // 100 s in periods of 30 s: periods 0 to 3 (the last starts at 90 s).
        rotate(&pool, s.video, 30, 100).await;

        let mut seen = Vec::new();
        for period in 0..=3u32 {
            let reply = get(&app, &period_url(&s, &period.to_string()), Some(ORIGIN)).await;
            assert_eq!(reply.status, StatusCode::OK, "period {period}");
            assert_eq!(reply.body, period_key(&KEY, s.video, period), "period {period}");
            assert_ne!(reply.body, KEY, "the content key itself is never given for a rotated video");
            assert_eq!(reply.headers[header::CACHE_CONTROL], "no-store, private");
            seen.push(reply.body);
        }
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), 4, "every period has its own key");

        // A period the video does not have locks nothing, so there is nothing to give.
        assert_eq!(get(&app, &period_url(&s, "4"), Some(ORIGIN)).await.status, StatusCode::FORBIDDEN);
        assert_eq!(get(&app, &period_url(&s, "4000000"), Some(ORIGIN)).await.status, StatusCode::FORBIDDEN);

        // Asking for it the old way (no period) must not hand over the content key.
        let whole = get(&app, &s.url(), Some(ORIGIN)).await;
        assert_eq!(whole.status, StatusCode::FORBIDDEN);
        assert!(!whole.body.windows(16).any(|w| w == KEY));

        // Anything that is not a plain number is refused the same way as everything else.
        for bad in ["", "abc", "-1", "+1", "01", "1.5", "1%2F2", "99999999999999999999", "0x1"] {
            let reply = get(&app, &period_url(&s, bad), Some(ORIGIN)).await;
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "k={bad:?}");
        }
    }
}

db_test! {
    async fn a_video_made_before_rotation_has_one_key_and_no_periods(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed(&pool).await;
        assert_eq!(get(&app, &s.url(), Some(ORIGIN)).await.body, KEY);
        // A period of a video that has none would be a key that opens nothing: refused, not invented.
        let reply = get(&app, &period_url(&s, "0"), Some(ORIGIN)).await;
        assert_eq!(reply.status, StatusCode::FORBIDDEN);
        assert!(!reply.body.windows(16).any(|w| w == KEY));
    }
}

db_test! {
    async fn a_viewing_that_ends_gets_no_key_for_the_next_period(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed(&pool).await;
        rotate(&pool, s.video, 30, 100).await;
        assert_eq!(get(&app, &period_url(&s, "0"), Some(ORIGIN)).await.status, StatusCode::OK);

        // The owner revokes: the viewing ends. The player holds period 0 and the playlist, and wants period 1.
        sqlx::query("update playback_sessions set ended_at = now(), end_reason = 'access_revoked' where id = $1")
            .bind(s.session).execute(&pool).await.unwrap();
        for period in ["1", "2", "0"] {
            let reply = get(&app, &period_url(&s, period), Some(ORIGIN)).await;
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "period {period}");
            assert!(!reply.body.windows(16).any(|w| w == period_key(&KEY, s.video, 1)));
        }
    }
}

db_test! {
    async fn a_rotated_videos_allowance_of_keys_grows_with_its_length(pool: PgPool) {
        assert_eq!(fetch_cap(None, Some(100)), MAX_KEY_FETCHES_PER_SESSION);
        // 100 s in periods of 30 s: four periods, each asked for once per rendition (up to seven).
        assert_eq!(fetch_cap(Some(30), Some(100)), MAX_KEY_FETCHES_PER_SESSION + 4 * 7);
        assert!(fetch_cap(Some(30), Some(7200)) > 1_000, "two hours of video is more than a few keys");
        assert!(fetch_cap(Some(30), Some(i32::MAX)) > 0, "no overflow");

        let app = app(pool.clone());
        let s = seed(&pool).await;
        rotate(&pool, s.video, 30, 100).await;
        let cap = fetch_cap(Some(30), Some(100));
        sqlx::query("update playback_sessions set key_fetches = $2 where id = $1")
            .bind(s.session).bind(cap - 1).execute(&pool).await.unwrap();
        assert_eq!(get(&app, &period_url(&s, "1"), Some(ORIGIN)).await.status, StatusCode::OK);
        let reply = get(&app, &period_url(&s, "1"), Some(ORIGIN)).await;
        assert_eq!(reply.status, StatusCode::TOO_MANY_REQUESTS);
        assert!(!reply.body.windows(16).any(|w| w == period_key(&KEY, s.video, 1)));
    }
}

db_test! {
    async fn health_answers(pool: PgPool) {
        let reply = get(&app(pool), "/health", None).await;
        assert_eq!((reply.status, reply.body.as_slice()), (StatusCode::OK, &b"ok"[..]));
    }
}

// ---- watching through a share link: no account, the link is the credential -------------------

struct LinkSeed {
    owner: Uuid,
    video: Uuid,
    link: Uuid,
    session: Uuid,
    expires_at: DateTime<Utc>,
}

impl LinkSeed {
    fn claims(&self) -> PlaybackClaims {
        PlaybackClaims {
            session_id: self.session,
            video_id: self.video,
            user_id: ANONYMOUS_VIEWER,
            expires_at: self.expires_at,
        }
    }

    fn url(&self) -> String {
        format!(
            "/v1/keys/{}?t={}",
            self.video,
            signer().sign(&self.claims())
        )
    }

    /// The same link and video, with another visitor's session.
    async fn another_visitor(&self, pool: &PgPool) -> LinkSeed {
        let (session, expires_at) = new_link_session(pool, self.link, self.video).await;
        LinkSeed {
            owner: self.owner,
            video: self.video,
            link: self.link,
            session,
            expires_at,
        }
    }
}

/// A shared recording with an open link, and a visitor's session on it.
async fn seed_link(pool: &PgPool) -> LinkSeed {
    let owner = Uuid::new_v4();
    sqlx::query("insert into users (id, name, email, password_hash, role) values ($1, 'Asha', $2, 'x', 'creator')")
        .bind(owner)
        .bind(format!("{owner}@x.in"))
        .execute(pool)
        .await
        .unwrap();
    let video = seed_video(pool, owner, &KEY).await;
    let recording = Uuid::new_v4();
    sqlx::query("insert into recordings (id, owner_id, video_id, source, title, visibility) values ($1, $2, $3, 'extension', 'Shared', 'link')")
        .bind(recording)
        .bind(owner)
        .bind(video)
        .execute(pool)
        .await
        .unwrap();
    let link = Uuid::new_v4();
    sqlx::query("insert into share_links (id, code, recording_id) values ($1, $2, $3)")
        .bind(link)
        .bind(link.simple().to_string()[..22].to_owned())
        .bind(recording)
        .execute(pool)
        .await
        .unwrap();
    let (session, expires_at) = new_link_session(pool, link, video).await;
    LinkSeed {
        owner,
        video,
        link,
        session,
        expires_at,
    }
}

async fn new_link_session(pool: &PgPool, link: Uuid, video: Uuid) -> (Uuid, DateTime<Utc>) {
    let session = Uuid::new_v4();
    let expires_at =
        DateTime::from_timestamp((Utc::now() + Duration::hours(2)).timestamp(), 0).unwrap();
    sqlx::query("insert into playback_sessions (id, share_link_id, video_id, expires_at) values ($1, $2, $3, $4)")
        .bind(session)
        .bind(link)
        .bind(video)
        .bind(expires_at)
        .execute(pool)
        .await
        .unwrap();
    (session, expires_at)
}

db_test! {
    async fn a_link_viewing_gets_the_key_and_loses_it_when_the_link_is_closed(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed_link(&pool).await;
        let ok = get(&app, &s.url(), Some(ORIGIN)).await;
        assert_eq!((ok.status, ok.body.as_slice()), (StatusCode::OK, &KEY[..]));
        assert_eq!(ok.headers[header::CACHE_CONTROL], "no-store, private");

        sqlx::query("update share_links set revoked_at = now() where id = $1").bind(s.link).execute(&pool).await.unwrap();
        let after = get(&app, &s.url(), Some(ORIGIN)).await;
        assert_eq!(after.status, StatusCode::FORBIDDEN);
        assert!(!after.body.starts_with(&KEY));
        let (ended, reason): (bool, Option<String>) =
            sqlx::query_as("select ended_at is not null, end_reason from playback_sessions where id = $1")
                .bind(s.session).fetch_one(&pool).await.unwrap();
        assert_eq!((ended, reason.as_deref()), (true, Some("access_revoked")));
    }
}

db_test! {
    async fn each_way_of_closing_a_link_stops_its_keys(pool: PgPool) {
        let app = app(pool.clone());
        let s = seed_link(&pool).await;
        assert_eq!(get(&app, &s.url(), None).await.status, StatusCode::OK);

        // Made private.
        sqlx::query("update recordings set visibility = 'private' where video_id = $1").bind(s.video).execute(&pool).await.unwrap();
        assert_eq!(get(&app, &s.url(), None).await.status, StatusCode::FORBIDDEN);

        // Shared again, a fresh viewing works; then the recording is deleted.
        sqlx::query("update recordings set visibility = 'link' where video_id = $1").bind(s.video).execute(&pool).await.unwrap();
        let second = s.another_visitor(&pool).await;
        assert_eq!(get(&app, &second.url(), None).await.status, StatusCode::OK);
        sqlx::query("update recordings set deleted_at = now() where video_id = $1").bind(s.video).execute(&pool).await.unwrap();
        assert_eq!(get(&app, &second.url(), None).await.status, StatusCode::FORBIDDEN);

        // Restored, and then the link expires under a third viewing.
        sqlx::query("update recordings set deleted_at = null where video_id = $1").bind(s.video).execute(&pool).await.unwrap();
        let third = s.another_visitor(&pool).await;
        assert_eq!(get(&app, &third.url(), None).await.status, StatusCode::OK);
        sqlx::query("update share_links set expires_at = now() - interval '1 second' where id = $1").bind(s.link).execute(&pool).await.unwrap();
        assert_eq!(get(&app, &third.url(), None).await.status, StatusCode::FORBIDDEN);
        let reason: Option<String> = sqlx::query_scalar("select end_reason from playback_sessions where id = $1")
            .bind(third.session).fetch_one(&pool).await.unwrap();
        assert_eq!(reason.as_deref(), Some("expired"));
    }
}

db_test! {
    async fn visitors_do_not_share_one_key_budget(pool: PgPool) {
        // Two key fetches a day per viewer. If every visitor were the same nil "user", the third
        // fetch by anyone would be refused for everyone.
        let app = limited_app(pool.clone(), 10_000, 2);
        let a = seed_link(&pool).await;
        let b = a.another_visitor(&pool).await;
        assert_eq!(get(&app, &a.url(), None).await.status, StatusCode::OK);
        assert_eq!(get(&app, &a.url(), None).await.status, StatusCode::OK);
        assert_eq!(get(&app, &a.url(), None).await.status, StatusCode::TOO_MANY_REQUESTS, "a viewer's own third");
        assert_eq!(get(&app, &b.url(), None).await.status, StatusCode::OK, "another visitor is unaffected");
    }
}

db_test! {
    async fn a_token_must_describe_the_session_it_names(pool: PgPool) {
        let app = app(pool.clone());
        let link = seed_link(&pool).await;
        // A link session with a token that names an account.
        let as_user = PlaybackClaims { user_id: Uuid::new_v4(), ..link.claims() };
        let url = format!("/v1/keys/{}?t={}", link.video, signer().sign(&as_user));
        assert_eq!(get(&app, &url, None).await.status, StatusCode::FORBIDDEN);

        // A signed-in viewer's session with a token that claims to be a visitor.
        let account = seed(&pool).await;
        let as_visitor = PlaybackClaims { user_id: ANONYMOUS_VIEWER, ..account.claims() };
        let url = format!("/v1/keys/{}?t={}", account.video, signer().sign(&as_visitor));
        assert_eq!(get(&app, &url, None).await.status, StatusCode::FORBIDDEN);
        assert_eq!(get(&app, &account.url(), None).await.status, StatusCode::OK, "its own token still works");

        // A link session does not unlock another video.
        let elsewhere = seed_video(&pool, link.owner, &KEY).await;
        let moved = PlaybackClaims { video_id: elsewhere, ..link.claims() };
        let url = format!("/v1/keys/{elsewhere}?t={}", signer().sign(&moved));
        assert_eq!(get(&app, &url, None).await.status, StatusCode::FORBIDDEN);
    }
}
