//! The authorization matrix: every route of the API, called by every kind of caller, with the
//! outcome each one is allowed to get.
//!
//! This is the guard against forgetting an access check. It has two halves:
//!
//! * `every_route_gives_every_caller_the_intended_outcome` calls each route as an anonymous
//!   visitor, an enrolled student, a student who is not enrolled, the owning creator, another
//!   creator and an admin, and compares the status with the table below. Every probe gets a fresh
//!   set of resources, so destructive routes (delete, revoke, abort) cannot disturb later probes.
//! * `no_route_is_missing_from_the_matrix` reads the router source, collects every `.route(...)`
//!   with its methods, and fails if one is not in the table (a new endpoint with no declared
//!   policy) or if a row of the table no longer exists.
//!
//! Adding an endpoint means adding a row here and choosing, deliberately, who may call it.
//!
//! "Hidden" (404) is how the API answers a caller who is allowed to ask but not to know: someone
//! else's course looks exactly like one that does not exist.

mod common;

use axum::http::Method;
use common::*;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;
use zeno_core::playback::PlaybackClaims;

macro_rules! db_test {
    ($(#[$meta:meta])* async fn $name:ident($pool:ident: PgPool) $body:block) => {
        #[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
        $(#[$meta])*
        async fn $name($pool: PgPool) $body
    };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Actor {
    Anonymous,
    /// Enrolled in the course under test.
    Student,
    /// A student who is not.
    Outsider,
    /// The creator who owns the course.
    Owner,
    OtherCreator,
    Admin,
}

const ACTORS: [Actor; 6] = [
    Actor::Anonymous,
    Actor::Student,
    Actor::Outsider,
    Actor::Owner,
    Actor::OtherCreator,
    Actor::Admin,
];

/// What a caller may get back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Out {
    /// Anything but "missing", "wrong method" or a crash: the route is reachable.
    Open,
    /// Past the access checks: not 401, 403, 404, 405 or a crash. (A malformed request body or a
    /// state conflict is fine; it still means the caller was let in.)
    Allowed,
    Unauthorized,
    Forbidden,
    Hidden,
    /// The playback token was accepted (whatever the playlist lookup then did).
    TokenAccepted,
}

impl Out {
    fn holds(self, status: u16) -> bool {
        let reachable = status < 500 && !matches!(status, 401 | 403 | 404 | 405);
        match self {
            Out::Open => reachable,
            Out::Allowed => reachable && status != 401 && status != 403,
            Out::Unauthorized => status == 401,
            Out::Forbidden => status == 403,
            Out::Hidden => status == 404,
            Out::TokenAccepted => status != 401 && status != 403 && status != 405,
        }
    }
}

#[test]
fn public_route_expectation_rejects_auth_gates() {
    assert!(!Out::Open.holds(401));
    assert!(!Out::Open.holds(403));
    assert!(Out::Open.holds(200));
}

/// Who may call a route, as a policy.
#[derive(Clone, Copy, Debug)]
enum Class {
    /// Anyone, signed in or not.
    Public,
    /// Public auth endpoints probed with deliberately invalid credentials: rejection is about
    /// those credentials, not an account gate on the route.
    InvalidCredential,
    /// Any signed-in account.
    Signed,
    /// A signed-in caller asking about something that is not there (a comment that does not exist): it is
    /// nobody's to remove, so everyone signed in is told it is missing and nobody who is not signed in
    /// learns anything. Whether the author and the owner can remove one is tested where comments are made.
    /// (Connecting Google is one too: these probes run without Google sign-in set up; tests/google_sign_in.rs
    /// covers it with Google.)
    SignedFindsNothing,
    /// A Google sign-up waiting to be finished in this browser. These probes have none, so everyone, signed in or
    /// not, is told nothing is waiting; finishing one is tested in tests/google_sign_in.rs.
    NothingWaiting,
    /// Creators and admins; the route is not about one particular resource.
    Creator,
    /// A creator's own resource (a course, lesson or video): the owner and admins. Other
    /// creators see it as missing; students are turned away by role.
    Owned,
    /// Only the creator who made it. Admins cannot yet delete someone's video or finish their
    /// upload (a moderation takedown is planned for the admin console); everyone else sees
    /// nothing, and students are turned away by role first.
    OwnerOnly,
    /// Reading a video: its owner and admins; anyone else, students included, is told it is
    /// missing (the video API does not reveal which videos exist).
    VideoRead,
    /// Like `Owned`, but a creator who is not the owner is refused (403) rather than told the
    /// resource is missing, because the route names a video the caller may know exists.
    OwnedRefused,
    /// Playing a lesson: the owner, admins and enrolled students.
    LessonPlay,
    /// A playback session's own viewer.
    SessionViewer,
    /// Enrolled students only; everyone else, creators included, sees nothing.
    EnrolledOnly,
    /// The person who placed the order (in these probes, the student who is not enrolled);
    /// everyone else, the course's creator and admins included, sees nothing.
    Buyer,
    /// Admins only: everyone else, creators included, is refused.
    AdminOnly,
    /// Staff lookup of a resource deliberately absent from the fixture.
    AdminMissing,
    /// A server-to-server call authorised by a signature, not by who is signed in: every caller
    /// here, whatever they hold, is refused without one.
    Webhook,
    /// Course analytics is visible only to the owning creator.
    CourseAnalytics,
    /// A workspace's people, whatever they are in it: the owner and the student who is a member; everyone else
    /// is told it is not there.
    WorkspaceMember,
    /// What a workspace's owners and admins do: the owner may; the student, who is only a member, is refused; everyone
    /// else is told it is not there. (There is no workspace admin among these actors: the platform's own admin is
    /// not in the workspace, so is no more than a stranger to it.)
    WorkspaceManager,
    /// Putting a recording in a workspace: only the person who made it (the owner here, who is in the workspace);
    /// the student, who is in it too, is told there is no such recording, as is everyone else.
    WorkspaceMaker,
    /// Any signed-in account, but only with proof of the account's password, which these probes do not have: everyone
    /// signed in is refused (403), and nobody who is not signed in learns anything.
    PasswordGated,
    /// Authorised by the playback token alone (players send no cookies).
    TokenValid,
    /// No token, or one that does not belong to the session.
    TokenRefused,
}

fn expect(class: Class, actor: Actor) -> Out {
    use Actor::*;
    match (class, actor) {
        (Class::Public, _) => Out::Open,
        (Class::InvalidCredential, _) => Out::Unauthorized,
        (Class::Signed, Anonymous) => Out::Unauthorized,
        (Class::Signed, _) => Out::Allowed,
        (Class::SignedFindsNothing, Anonymous) => Out::Unauthorized,
        (Class::SignedFindsNothing, _) => Out::Hidden,
        (Class::NothingWaiting, _) => Out::Hidden,
        (Class::Creator, Anonymous) => Out::Unauthorized,
        (Class::Creator, Student | Outsider) => Out::Forbidden,
        (Class::Creator, _) => Out::Allowed,
        (Class::Owned, Anonymous) => Out::Unauthorized,
        (Class::Owned, Student | Outsider) => Out::Forbidden,
        (Class::Owned, OtherCreator) => Out::Hidden,
        (Class::Owned, Owner | Admin) => Out::Allowed,
        (Class::OwnerOnly, Anonymous) => Out::Unauthorized,
        (Class::OwnerOnly, Student | Outsider) => Out::Forbidden,
        (Class::OwnerOnly, OtherCreator | Admin) => Out::Hidden,
        (Class::OwnerOnly, Owner) => Out::Allowed,
        (Class::VideoRead, Anonymous) => Out::Unauthorized,
        (Class::VideoRead, Student | Outsider | OtherCreator) => Out::Hidden,
        (Class::VideoRead, Owner | Admin) => Out::Allowed,
        (Class::OwnedRefused, Anonymous) => Out::Unauthorized,
        (Class::OwnedRefused, Student | Outsider | OtherCreator) => Out::Forbidden,
        (Class::OwnedRefused, Owner | Admin) => Out::Allowed,
        (Class::LessonPlay, Anonymous) => Out::Unauthorized,
        (Class::LessonPlay, Student | Owner | Admin) => Out::Allowed,
        (Class::LessonPlay, Outsider | OtherCreator) => Out::Forbidden,
        (Class::SessionViewer, Anonymous) => Out::Unauthorized,
        (Class::SessionViewer, Student) => Out::Allowed,
        (Class::SessionViewer, _) => Out::Hidden,
        (Class::EnrolledOnly, Anonymous) => Out::Unauthorized,
        (Class::EnrolledOnly, Student) => Out::Allowed,
        (Class::EnrolledOnly, _) => Out::Hidden,
        (Class::Buyer, Anonymous) => Out::Unauthorized,
        (Class::Buyer, Outsider) => Out::Allowed,
        (Class::Buyer, _) => Out::Hidden,
        (Class::AdminOnly, Anonymous) => Out::Unauthorized,
        (Class::AdminOnly, Admin) => Out::Allowed,
        (Class::AdminOnly, _) => Out::Forbidden,
        (Class::AdminMissing, Anonymous) => Out::Unauthorized,
        (Class::AdminMissing, Admin) => Out::Hidden,
        (Class::AdminMissing, _) => Out::Forbidden,
        (Class::Webhook, _) => Out::Unauthorized,
        (Class::CourseAnalytics, Anonymous) => Out::Unauthorized,
        (Class::CourseAnalytics, Student | Outsider | Admin) => Out::Forbidden,
        (Class::CourseAnalytics, OtherCreator) => Out::Hidden,
        (Class::CourseAnalytics, Owner) => Out::Allowed,
        (Class::WorkspaceMember, Anonymous) => Out::Unauthorized,
        (Class::WorkspaceMember, Owner | Student) => Out::Allowed,
        (Class::WorkspaceMember, _) => Out::Hidden,
        (Class::WorkspaceManager, Anonymous) => Out::Unauthorized,
        (Class::WorkspaceManager, Owner) => Out::Allowed,
        (Class::WorkspaceManager, Student) => Out::Forbidden,
        (Class::WorkspaceManager, _) => Out::Hidden,
        (Class::WorkspaceMaker, Anonymous) => Out::Unauthorized,
        (Class::WorkspaceMaker, Owner) => Out::Allowed,
        (Class::WorkspaceMaker, _) => Out::Hidden,
        (Class::PasswordGated, Anonymous) => Out::Unauthorized,
        (Class::PasswordGated, _) => Out::Forbidden,
        (Class::TokenValid, _) => Out::TokenAccepted,
        (Class::TokenRefused, _) => Out::Forbidden,
    }
}

#[derive(Clone, Copy)]
enum Token {
    None,
    Valid,
    Missing,
    /// Signed by the right key, but for a different session.
    OtherSession,
}

#[derive(Clone, Copy)]
enum Body {
    None,
    Json(fn(&World, Actor) -> Value),
    /// Not a decodable image, but declared as one: gets past the content-type filter so the
    /// caller's rights are what decides the outcome.
    Image,
}

struct Row {
    method: Method,
    path: &'static str,
    class: Class,
    body: Body,
    token: Token,
    needs_upload: bool,
    /// Sent without the caller's cookies. For calls that would end the shared session the other
    /// probes rely on (sign out, token rotation); what they do to a signed-in caller is covered
    /// by the auth suites.
    cookieless: bool,
}

fn row(method: Method, path: &'static str, class: Class) -> Row {
    Row {
        method,
        path,
        class,
        body: Body::None,
        token: Token::None,
        needs_upload: false,
        cookieless: false,
    }
}

impl Row {
    fn json(mut self, body: fn(&World, Actor) -> Value) -> Self {
        self.body = Body::Json(body);
        self
    }

    fn image(mut self) -> Self {
        self.body = Body::Image;
        self
    }

    fn token(mut self, token: Token) -> Self {
        self.token = token;
        self
    }

    fn upload(mut self) -> Self {
        self.needs_upload = true;
        self
    }

    fn cookieless(mut self) -> Self {
        self.cookieless = true;
        self
    }
}

fn actor_name(actor: Actor) -> String {
    format!("{actor:?}").to_lowercase()
}

/// Everything one probe may point at, created fresh for that probe.
struct World {
    course: Uuid,
    lesson: Uuid,
    video: Uuid,
    /// A recording the owner has made, shared through one open link.
    recording: Uuid,
    link: Uuid,
    /// That link's public code.
    share_code: String,
    /// A real, unfinished multipart upload owned by the owner (only when a route needs one).
    upload: Uuid,
    session: Uuid,
    token: String,
    other_token: String,
    student: Uuid,
    /// An order placed by the outsider.
    order: Uuid,
    /// A coupon made by the owner.
    coupon: Uuid,
    /// A payout the owner has asked for.
    payout: Uuid,
    owner: Uuid,
    /// A workspace the owner made, with the student in it as a member.
    workspace: Uuid,
    /// An invitation to it that is still open.
    invite: Uuid,
    slug: String,
    handle: &'static str,
    outsider_email: String,
}

struct Actors {
    owner: Jar,
    other: Jar,
    student: Jar,
    outsider: Jar,
    admin: Jar,
    anonymous: Jar,
    owner_id: Uuid,
    student_id: Uuid,
    outsider_id: Uuid,
}

impl Actors {
    fn jar(&self, actor: Actor) -> &Jar {
        match actor {
            Actor::Anonymous => &self.anonymous,
            Actor::Student => &self.student,
            Actor::Outsider => &self.outsider,
            Actor::Owner => &self.owner,
            Actor::OtherCreator => &self.other,
            Actor::Admin => &self.admin,
        }
    }
}

async fn user_id(pool: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar("select id from users where email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn actors(app: &App, pool: &PgPool) -> Actors {
    let owner = signup_creator(app, "owner@matrix.in").await;
    let other = signup_creator(app, "other@matrix.in").await;
    let student = signup_verified_as(app, "student@matrix.in", "student").await;
    let outsider = signup_verified_as(app, "outsider@matrix.in", "student").await;
    // Admins cannot register themselves: promote an account, then sign in again so the new role
    // is in the session.
    signup_creator(app, "admin@matrix.in").await;
    sqlx::query("update users set role = 'admin' where email = 'admin@matrix.in'")
        .execute(pool)
        .await
        .unwrap();
    let admin = Jar::of(&login(app, "admin@matrix.in", PASSWORD).await);
    let owner_id = user_id(pool, "owner@matrix.in").await;
    sqlx::query(
        "insert into creator_profiles (user_id, handle, display_name) \
         values ($1, 'matrix-owner', 'Matrix Owner')",
    )
    .bind(owner_id)
    .execute(pool)
    .await
    .unwrap();
    Actors {
        owner,
        other,
        student,
        outsider,
        admin,
        anonymous: Jar::default(),
        owner_id,
        student_id: user_id(pool, "student@matrix.in").await,
        outsider_id: user_id(pool, "outsider@matrix.in").await,
    }
}

async fn world(app: &App, pool: &PgPool, actors: &Actors, needs_upload: bool) -> World {
    let (course, video, lesson, session) = (
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
        Uuid::new_v4(),
    );
    let slug = format!("matrix-{}", &course.simple().to_string()[..12]);
    sqlx::query(
        "insert into courses (id, creator_id, title, slug, price_paise, status, published_at) \
         values ($1, $2, 'Matrix course', $3, 0, 'published', now())",
    )
    .bind(course)
    .bind(actors.owner_id)
    .bind(&slug)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into videos \
            (id, owner_id, title, original_filename, content_type, size_bytes, part_size, \
             source_key, status, duration_seconds) \
         values ($1,$2,'Lesson','lesson.mp4','video/mp4',1,5242880,$3,'ready',600)",
    )
    .bind(video)
    .bind(actors.owner_id)
    .bind(format!("uploads/{video}"))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("insert into lessons (id, course_id, position, video_id, title) values ($1,$2,1,$3,'Lesson')")
        .bind(lesson)
        .bind(course)
        .bind(video)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("insert into enrollments (user_id, course_id, source) values ($1, $2, 'free')")
        .bind(actors.student_id)
        .bind(course)
        .execute(pool)
        .await
        .unwrap();
    let expires_at =
        chrono::DateTime::from_timestamp(chrono::Utc::now().timestamp() + 7200, 0).unwrap();
    sqlx::query(
        "insert into playback_sessions (id, user_id, video_id, expires_at, lesson_id) \
         values ($1, $2, $3, $4, $5)",
    )
    .bind(session)
    .bind(actors.student_id)
    .bind(video)
    .bind(expires_at)
    .bind(lesson)
    .execute(pool)
    .await
    .unwrap();
    let coupon = Uuid::new_v4();
    sqlx::query(
        "insert into coupons (id, creator_id, code, kind, value) values ($1, $2, $3, 'percent', 10)",
    )
    .bind(coupon)
    .bind(actors.owner_id)
    .bind(format!("M{}", coupon.simple().to_string()[..10].to_uppercase()))
    .execute(pool)
    .await
    .unwrap();
    // A creator has one open payout at a time, so the previous probe's is cleared away first.
    let payout = Uuid::new_v4();
    sqlx::query("delete from payouts where creator_id = $1 and status = 'requested'")
        .bind(actors.owner_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("insert into payouts (id, creator_id, amount_paise) values ($1, $2, 60000)")
        .bind(payout)
        .bind(actors.owner_id)
        .execute(pool)
        .await
        .unwrap();
    let order = Uuid::new_v4();
    sqlx::query(
        "insert into orders (id, user_id, course_id, amount_paise, price_snapshot, status,             provider, provider_order_id, expires_at)          values ($1, $2, $3, 49900,             jsonb_build_object('v', 1, 'course_id', $3::text, 'course_title', 'Matrix course',                 'course_slug', $4::text, 'creator_id', $5::text, 'list_price_paise', 49900,                 'discount_paise', 0, 'amount_paise', 49900, 'currency', 'INR'),             'pending', 'fake', $6, now() + interval '30 minutes')",
    )
    .bind(order)
    .bind(actors.outsider_id)
    .bind(course)
    .bind(&slug)
    .bind(actors.owner_id)
    .bind(format!("order_matrix_{}", order.simple()))
    .execute(pool)
    .await
    .unwrap();
    let sign = |session_id: Uuid| {
        app.state.config.playback.sign(&PlaybackClaims {
            session_id,
            video_id: video,
            user_id: actors.student_id,
            expires_at,
        })
    };
    // The API caps unfinished uploads per account; earlier probes may have left some.
    sqlx::query("delete from videos where status = 'uploading'")
        .execute(pool)
        .await
        .unwrap();
    let upload = if needs_upload {
        let created = app
            .post("/v1/videos")
            .jar(&actors.owner)
            .json(
                json!({"filename": "m.mp4", "size_bytes": 1_048_576, "content_type": "video/mp4"}),
            )
            .send()
            .await;
        assert_eq!(created.status.as_u16(), 201, "{:?}", created.body);
        Uuid::parse_str(created.body["video"]["id"].as_str().unwrap()).unwrap()
    } else {
        Uuid::nil()
    };
    let recording = Uuid::new_v4();
    sqlx::query("insert into recordings (id, owner_id, source, title) values ($1, $2, 'extension', 'Matrix recording')")
        .bind(recording)
        .bind(actors.owner_id)
        .execute(pool)
        .await
        .unwrap();
    let link = Uuid::new_v4();
    let share_code = link.simple().to_string()[..22].to_owned();
    sqlx::query("insert into share_links (id, code, recording_id) values ($1, $2, $3)")
        .bind(link)
        .bind(&share_code)
        .bind(recording)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update recordings set visibility = 'link' where id = $1")
        .bind(recording)
        .execute(pool)
        .await
        .unwrap();
    let (workspace, invite) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("insert into workspaces (id, name) values ($1, 'Matrix team')")
        .bind(workspace)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("update recordings set workspace_id = $1 where id = $2")
        .bind(workspace)
        .bind(recording)
        .execute(pool)
        .await
        .unwrap();
    for (user, role) in [(actors.owner_id, "owner"), (actors.student_id, "member")] {
        sqlx::query("insert into workspace_members (workspace_id, user_id, role) values ($1, $2, $3::workspace_role)")
            .bind(workspace)
            .bind(user)
            .bind(role)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "insert into workspace_invites (id, workspace_id, email, role, token_hash, invited_by, expires_at)          values ($1, $2, 'invitee@matrix.in', 'member', $3, $4, now() + interval '7 days')",
    )
    .bind(invite)
    .bind(workspace)
    .bind(Uuid::new_v4().as_bytes().to_vec())
    .bind(actors.owner_id)
    .execute(pool)
    .await
    .unwrap();
    World {
        course,
        lesson,
        video,
        recording,
        link,
        share_code,
        upload,
        session,
        token: sign(session),
        other_token: sign(Uuid::new_v4()),
        student: actors.student_id,
        order,
        coupon,
        payout,
        owner: actors.owner_id,
        workspace,
        invite,
        slug,
        handle: "matrix-owner",
        outsider_email: "outsider@matrix.in".into(),
    }
}

fn fill(path: &str, world: &World) -> String {
    path.replace("{course}", &world.course.to_string())
        .replace("{lesson}", &world.lesson.to_string())
        .replace("{video}", &world.video.to_string())
        .replace("{recording}", &world.recording.to_string())
        .replace("{link}", &world.link.to_string())
        .replace("{comment}", &Uuid::new_v4().to_string())
        .replace("{code}", &world.share_code)
        .replace("{upload}", &world.upload.to_string())
        .replace("{session}", &world.session.to_string())
        .replace("{student}", &world.student.to_string())
        .replace("{owner}", &world.owner.to_string())
        .replace("{workspace}", &world.workspace.to_string())
        .replace("{invite}", &world.invite.to_string())
        .replace("{order}", &world.order.to_string())
        .replace("{coupon}", &world.coupon.to_string())
        .replace("{payout}", &world.payout.to_string())
        .replace("{flag}", "matrix_flag")
        .replace("{slug}", &world.slug)
        .replace("{handle}", world.handle)
        .replace("{file}", "144p.m3u8")
}

fn rows() -> Vec<Row> {
    use Class::*;
    let (get, post, put, patch, delete) = (
        Method::GET,
        Method::POST,
        Method::PUT,
        Method::PATCH,
        Method::DELETE,
    );
    vec![
        // Platform
        row(get.clone(), "/health", Public),
        row(get.clone(), "/ready", Public),
        // Accounts: reachable by anyone; what they do with a stranger is tested in the auth suites.
        row(post.clone(), "/v1/auth/register", Public).json(|_, a| {
            json!({"name": "Matrix", "email": format!("new-{}@matrix.in", actor_name(a)), "password": PASSWORD, "age_confirmed": true})
        }),
        row(post.clone(), "/v1/auth/verify-email", Public).json(|_, _| json!({"token": "nope"})),
        row(post.clone(), "/v1/auth/resend-verification", Public).json(|_, _| json!({"email": "nobody@matrix.in"})),
        row(post.clone(), "/v1/auth/login", InvalidCredential).json(|_, actor| json!({"email": format!("nobody-{}@matrix.in", actor_name(actor)), "password": PASSWORD})),
        row(post.clone(), "/v1/auth/refresh", InvalidCredential).cookieless(),
        row(post.clone(), "/v1/auth/logout", Public).cookieless(),
        row(post.clone(), "/v1/auth/forgot-password", Public).json(|_, _| json!({"email": "nobody@matrix.in"})),
        row(post.clone(), "/v1/auth/reset-password", Public).json(|_, _| json!({"token": "nope", "password": PASSWORD})),
        row(get.clone(), "/v1/auth/me", Signed),
        row(patch.clone(), "/v1/auth/me", Signed).json(|_, _| json!({"name": "Matrix Person"})),
        row(post.clone(), "/v1/auth/change-password", Signed).json(|_, _| json!({"current_password": "irrelevant", "new_password": "short"})),
        row(get.clone(), "/v1/auth/activity", Signed),
        // Signing in with Google. Without it set up, starting and coming back send the browser to the sign-in page
        // (a redirect, for anyone); what each does with Google is in tests/google_sign_in.rs.
        row(get.clone(), "/v1/auth/providers", Public),
        row(get.clone(), "/v1/auth/connections", Signed),
        row(get.clone(), "/v1/auth/google/start", Public),
        row(get.clone(), "/v1/auth/google/callback?code=c&state=s", Public),
        row(get.clone(), "/v1/auth/google/pending", NothingWaiting),
        row(post.clone(), "/v1/auth/google/complete", NothingWaiting).json(|_, _| json!({"name": "Matrix Person", "age_confirmed": true})),
        row(post.clone(), "/v1/auth/google/connect", SignedFindsNothing).json(|_, _| json!({"password": PASSWORD})),
        row(delete.clone(), "/v1/auth/google", Signed),
        // Public catalogue
        row(get.clone(), "/v1/public/courses", Public),
        row(get.clone(), "/v1/public/courses/{slug}", Public),
        row(get.clone(), "/v1/public/creators/{handle}", Public),
        // Courses
        row(post.clone(), "/v1/courses", Creator).json(|_, a| json!({"title": format!("Course by {}", actor_name(a))})),
        row(get.clone(), "/v1/courses", Creator),
        row(get.clone(), "/v1/courses/{course}", Owned),
        row(patch.clone(), "/v1/courses/{course}", Owned).json(|_, _| json!({"version": 1, "title": "Renamed course"})),
        row(delete.clone(), "/v1/courses/{course}", Owned),
        row(post.clone(), "/v1/courses/{course}/publish", Owned).json(|_, _| json!({"version": 1})),
        row(post.clone(), "/v1/courses/{course}/unpublish", Owned).json(|_, _| json!({"version": 1})),
        row(put.clone(), "/v1/courses/{course}/thumbnail", Owned).image(),
        row(delete.clone(), "/v1/courses/{course}/thumbnail", Owned),
        // Lessons
        row(get.clone(), "/v1/courses/{course}/lessons", Owned),
        row(post.clone(), "/v1/courses/{course}/lessons", Owned).json(|w, _| json!({"title": "Another", "video_id": w.video})),
        row(put.clone(), "/v1/courses/{course}/lessons/order", Owned).json(|w, _| json!({"lesson_ids": [w.lesson]})),
        row(patch.clone(), "/v1/lessons/{lesson}", Owned).json(|_, _| json!({"title": "Edited"})),
        row(delete.clone(), "/v1/lessons/{lesson}", Owned),
        row(post.clone(), "/v1/lessons/{lesson}/play", LessonPlay),
        // Enrollment
        row(post.clone(), "/v1/courses/{course}/enroll", Signed),
        // Payments: anyone signed in may start checkout (what comes of it depends on the course,
        // not the person); an order is its buyer's alone.
        row(post.clone(), "/v1/checkout/{course}", Signed),
        row(post.clone(), "/v1/checkout/{course}/preview", Signed).json(|_, _| json!({"coupon": "NOSUCH"})),
        // Coupons: creators make their own; only the owner (or an admin) changes one.
        row(post.clone(), "/v1/coupons", Creator).json(|_, a| json!({"code": format!("MATRIX{}", actor_name(a).to_uppercase()), "kind": "percent", "value": 10})),
        row(get.clone(), "/v1/coupons", Creator),
        row(patch.clone(), "/v1/coupons/{coupon}", Owned).json(|_, _| json!({"active": true})),
        row(get.clone(), "/v1/orders/{order}", Buyer),
        // Earnings and payouts: a creator's own money. Admins run the payouts and the book.
        row(get.clone(), "/v1/me/earnings", Creator),
        row(get.clone(), "/v1/me/earnings/entries", Creator),
        row(get.clone(), "/v1/me/earnings/export.csv", Creator),
        row(get.clone(), "/v1/me/payouts", Creator),
        row(post.clone(), "/v1/me/payouts", Creator).json(|_, _| json!({"amount_paise": 999_999_999})),
        row(post.clone(), "/v1/me/payouts/{payout}/cancel", OwnerOnly).json(|_, _| json!({})),
        row(get.clone(), "/v1/admin/payouts", AdminOnly),
        row(get.clone(), "/v1/admin/users", AdminOnly),
        row(get.clone(), "/v1/admin/users/{student}", AdminOnly),
        row(get.clone(), "/v1/admin/account-views/{student}", AdminMissing),
        row(post.clone(), "/v1/admin/account-views/{student}/close", AdminOnly),
        row(get.clone(), "/v1/admin/operations?section=orders", AdminOnly),
        row(get.clone(), "/v1/admin/orders/{order}", AdminOnly),
        row(post.clone(), "/v1/admin/orders/{order}/payload", AdminMissing).json(|w, _| json!({"source":"payment","event_id":w.video,"reason":"matrix"})),
        row(post.clone(), "/v1/admin/jobs/{video}/retry", AdminMissing).json(|_, _| json!({"reason":"matrix"})),
        row(patch.clone(), "/v1/admin/flags/{flag}", AdminOnly).json(|_, _| json!({"enabled":true,"reason":"matrix"})),
        row(post.clone(), "/v1/admin/payouts/{payout}/pay", AdminOnly).json(|_, _| json!({"method": "upi", "reference": "UTR123456"})),
        row(post.clone(), "/v1/admin/payouts/{payout}/cancel", AdminOnly).json(|_, _| json!({"reason": "matrix probe"})),
        row(get.clone(), "/v1/admin/ledger/integrity", AdminOnly),
        row(post.clone(), "/v1/admin/creators/{owner}/payments", AdminOnly).json(|w, _| json!({"plan_id": "starter", "amount_paise": 0, "reference": "matrix probe", "paid_through": (chrono::Utc::now() + chrono::Duration::days(30)).to_rfc3339(), "reason": format!("matrix {}", w.owner)})),
        row(post.clone(), "/v1/admin/ledger/backfill", AdminOnly).json(|_, _| json!({})),
        row(post.clone(), "/v1/admin/ledger/adjustments", AdminOnly).json(|w, _| json!({"creator_id": w.owner, "amount_paise": 100, "reason": "matrix probe"})),
        row(get.clone(), "/v1/orders/{order}/invoice", Buyer),
        row(get.clone(), "/v1/orders/{order}/invoice.pdf", Buyer),
        // Refunds: a buyer asks; only the course's creator (or an admin) decides.
        row(post.clone(), "/v1/orders/{order}/request-refund", Buyer).json(|_, _| json!({"reason": "Not what I expected"})),
        row(post.clone(), "/v1/orders/{order}/refund", Owned).json(|_, _| json!({})),
        row(post.clone(), "/v1/orders/{order}/refund/decline", Owned).json(|_, _| json!({"reason": "Outside the policy"})),
        row(get.clone(), "/v1/courses/{course}/refunds", Owned),
        row(post.clone(), "/v1/courses/{course}/grants", Owned).json(|w, _| json!({"user": w.outsider_email})),
        row(delete.clone(), "/v1/courses/{course}/grants/{student}?reason=matrix", Owned),
        row(get.clone(), "/v1/courses/{course}/students", Owned),
        row(get.clone(), "/v1/courses/{course}/students.csv", Owned),
        row(patch.clone(), "/v1/courses/{course}/students/{student}", Owned)
            .json(|_, _| json!({"expires_at": "2090-01-01T00:00:00Z"})),
        row(post.clone(), "/v1/courses/{course}/students/{student}/end-sessions", Owned),
        row(get.clone(), "/v1/me/courses", Signed),
        // Progress
        row(get.clone(), "/v1/courses/{course}/progress", EnrolledOnly),
        row(get.clone(), "/v1/me/continue-watching", Signed),
        row(get.clone(), "/v1/me/storage", Signed),
        row(get.clone(), "/v1/me/plan", Signed),
        row(get.clone(), "/v1/me/usage", Signed),
        row(get.clone(), "/v1/me/consents", Signed),
        row(put.clone(), "/v1/me/consents", Signed).json(|_, _| json!({"privacy_version": zeno_api::privacy::routes::PRIVACY_VERSION, "terms_version": zeno_api::privacy::routes::TERMS_VERSION, "analytics": false, "marketing_email": false})),
        row(get.clone(), "/v1/me/export", Signed),
        row(post.clone(), "/v1/me/export", Signed).json(|_, _| json!({})),
        row(get.clone(), "/v1/me/export/download", SignedFindsNothing),
        row(delete.clone(), "/v1/me", PasswordGated).json(|_, _| json!({"password": "not-the-password"})),
        row(get.clone(), "/v1/me/deletion", Signed),
        row(delete.clone(), "/v1/me/deletion", Signed),
        row(post.clone(), "/v1/me/deletion/confirm", Signed).json(|_, _| json!({"token": "not-a-token"})),
        // Workspaces
        row(post.clone(), "/v1/workspaces", Signed).json(|_, a| json!({"name": format!("Matrix {}", actor_name(a))})),
        row(get.clone(), "/v1/workspaces", Signed),
        row(get.clone(), "/v1/workspaces/{workspace}", WorkspaceMember),
        row(patch.clone(), "/v1/workspaces/{workspace}", WorkspaceManager).json(|_, _| json!({"name": "Renamed team"})),
        row(delete.clone(), "/v1/workspaces/{workspace}", WorkspaceManager),
        row(patch.clone(), "/v1/workspaces/{workspace}/members/{student}", WorkspaceManager).json(|_, _| json!({"role": "admin"})),
        row(delete.clone(), "/v1/workspaces/{workspace}/members/{owner}", WorkspaceManager),
        row(get.clone(), "/v1/workspaces/{workspace}/invites", WorkspaceManager),
        row(post.clone(), "/v1/workspaces/{workspace}/invites", WorkspaceManager).json(|_, _| json!({"email": "new@matrix.in", "role": "member"})),
        row(delete.clone(), "/v1/workspaces/{workspace}/invites/{invite}", WorkspaceManager),
        row(get.clone(), "/v1/workspaces/{workspace}/recordings", WorkspaceMember),
        row(put.clone(), "/v1/workspaces/{workspace}/recordings/{recording}", WorkspaceMaker),
        row(delete.clone(), "/v1/workspaces/{workspace}/recordings/{recording}", WorkspaceManager),
        row(post.clone(), "/v1/invites/accept", Signed).json(|_, _| json!({"token": "not-a-token"})),
        // Profile
        row(get.clone(), "/v1/me/profile", Creator),
        row(put.clone(), "/v1/me/profile", Creator).json(|_, a| {
            json!({"handle": format!("matrix-{}", actor_name(a)), "display_name": "Matrix Person"})
        }),
        row(put.clone(), "/v1/me/profile/avatar", Creator).image(),
        row(delete.clone(), "/v1/me/profile/avatar", Creator),
        // Videos
        row(post.clone(), "/v1/videos", Creator)
            .json(|_, _| json!({"filename": "m.mp4", "size_bytes": 1_048_576, "content_type": "video/mp4"})),
        row(post.clone(), "/v1/videos/streaming", Creator)
            .json(|_, _| json!({"filename": "m.webm", "content_type": "video/webm"})),
        row(get.clone(), "/v1/videos/{video}", VideoRead),
        row(delete.clone(), "/v1/videos/{video}", OwnerOnly),
        row(post.clone(), "/v1/videos/{upload}/parts", OwnerOnly)
            .json(|_, _| json!({"number": 1, "size": 1_048_576, "last": true}))
            .upload(),
        row(get.clone(), "/v1/videos/{upload}/upload", OwnerOnly).upload(),
        row(post.clone(), "/v1/videos/{upload}/complete", OwnerOnly).upload(),
        row(post.clone(), "/v1/videos/{upload}/abort", OwnerOnly).upload(),
        row(post.clone(), "/v1/videos/{video}/play", OwnedRefused),
        // Recordings: a person's own library. Admins cannot read or change someone else's.
        row(post.clone(), "/v1/recordings", Creator).json(|_, _| json!({"source": "upload"})),
        row(get.clone(), "/v1/recordings", Creator),
        row(get.clone(), "/v1/recordings/{recording}", OwnerOnly),
        row(patch.clone(), "/v1/recordings/{recording}", OwnerOnly).json(|_, _| json!({"version": 1, "title": "Renamed"})),
        row(delete.clone(), "/v1/recordings/{recording}", OwnerOnly),
        row(put.clone(), "/v1/recordings/{recording}/video", OwnerOnly).json(|world, _| json!({"video_id": world.video})),
        // Share links. The owner's side is the owner's alone; the visitor's side is open to anyone
        // holding the code, signed in or not.
        row(post.clone(), "/v1/recordings/{recording}/links", OwnerOnly).json(|_, _| json!({})),
        row(get.clone(), "/v1/recordings/{recording}/links", OwnerOnly),
        row(delete.clone(), "/v1/recordings/{recording}/links/{link}", OwnerOnly),
        // View numbers are the owner's alone.
        row(get.clone(), "/v1/recordings/{recording}/views", OwnerOnly),
        row(get.clone(), "/v1/s/{code}", Public),
        // What people say about it: anyone with the link reads; any signed-in account leaves one; the owner
        // reads their own conversation, and a comment is removed by its author or the owner.
        row(get.clone(), "/v1/s/{code}/comments", Public),
        row(post.clone(), "/v1/s/{code}/comments", Signed).json(|_, _| json!({"kind": "comment", "body": "Good one"})),
        row(get.clone(), "/v1/recordings/{recording}/comments", OwnerOnly),
        row(delete.clone(), "/v1/comments/{comment}", SignedFindsNothing),
        row(post.clone(), "/v1/s/{code}/play", Public).json(|_, _| json!({})),
        // Playback
        row(delete.clone(), "/v1/play/{session}", SessionViewer),
        row(post.clone(), "/v1/play/{session}/heartbeat", SessionViewer).json(|_, _| json!({"position_seconds": 5})),
        row(post.clone(), "/v1/play/{session}/events", TokenValid).json(|world, _| json!({"token": &world.token, "events": [{"seq": 1, "kind": "play_start"}]})),
        row(post.clone(), "/v1/play/{session}/events", TokenRefused).json(|world, _| json!({"token": &world.other_token, "events": [{"seq": 1, "kind": "play_start"}]})),
        row(get.clone(), "/v1/play/{session}/master.m3u8", TokenValid).token(Token::Valid),
        row(get.clone(), "/v1/play/{session}/master.m3u8", TokenRefused).token(Token::Missing),
        row(get.clone(), "/v1/play/{session}/master.m3u8", TokenRefused).token(Token::OtherSession),
        row(get.clone(), "/v1/play/{session}/{file}", TokenValid).token(Token::Valid),
        row(get.clone(), "/v1/play/{session}/{file}", TokenRefused).token(Token::Missing),
        // The provider's webhook: refused for everyone, whoever they are signed in as, without a valid signature
        row(post.clone(), "/v1/webhooks/razorpay", Webhook).json(|_, _| json!({"event": "payment.captured"})),
        // Analytics
        row(get.clone(), "/v1/analytics/courses/{course}", CourseAnalytics),
        row(get.clone(), "/v1/admin/analytics/playback", AdminOnly),
        // These mutate the shared fixture's media and authentication state.
        row(post.clone(), "/v1/admin/videos/{video}/takedown", AdminOnly).json(|_, _| json!({"reason":"matrix"})),
        row(post.clone(), "/v1/admin/users/{student}/action", AdminOnly).json(|_, _| json!({"action":"force_sign_out","reason":"matrix"})),
    ]
}

async fn probe(app: &App, actors: &Actors, world: &World, row: &Row, actor: Actor) -> u16 {
    let mut uri = fill(row.path, world);
    match row.token {
        Token::None => {}
        Token::Valid => uri = format!("{uri}?t={}", world.token),
        Token::Missing => {}
        Token::OtherSession => uri = format!("{uri}?t={}", world.other_token),
    }
    let jar = if row.cookieless {
        &actors.anonymous
    } else {
        actors.jar(actor)
    };
    let mut request = app.req(row.method.clone(), &uri).jar(jar);
    match row.body {
        Body::None => {}
        Body::Json(body) => request = request.json(body(world, actor)),
        Body::Image => request = request.raw_body(vec![0x89, b'P', b'N', b'G'], Some("image/png")),
    }
    request.send().await.status.as_u16()
}

db_test! {
    async fn every_route_gives_every_caller_the_intended_outcome(pool: PgPool) {
        let app = app(pool.clone());
        let actors = actors(&app, &pool).await;
        let mut failures = Vec::new();
        let mut probes = 0;
        for row in rows() {
            for actor in ACTORS {
                let world = world(&app, &pool, &actors, row.needs_upload).await;
                let status = probe(&app, &actors, &world, &row, actor).await;
                let want = expect(row.class, actor);
                probes += 1;
                if !want.holds(status) {
                    failures.push(format!(
                        "{:>6} {:<48} as {:<12} got {status}, wanted {want:?}",
                        row.method.as_str(),
                        row.path,
                        format!("{actor:?}"),
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {probes} probes broke the policy:\n{}",
            failures.len(),
            failures.join("\n")
        );
    }
}

// ---- completeness: no route without a declared policy ----

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone)]
struct RouteSig {
    /// Segments with every `:name` / `{name}` replaced by `:`.
    segments: Vec<String>,
    method: String,
}

fn segments(path: &str) -> Vec<String> {
    path.split('?')
        .next()
        .unwrap()
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s.starts_with(':') || s.starts_with('{') {
                ":".to_owned()
            } else {
                s.to_owned()
            }
        })
        .collect()
}

/// Every `.route("path", handlers)` in `src`, as (path literal, methods).
fn scan_routes(source: &str) -> Vec<(String, Vec<String>)> {
    let bytes: Vec<char> = source.chars().collect();
    let text: String = bytes.iter().collect();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(".route(") {
        let start = from + at + ".route(".len();
        from = start;
        let rest: Vec<char> = text[start..].chars().collect();
        let mut i = 0;
        while i < rest.len() && rest[i].is_whitespace() {
            i += 1;
        }
        if i >= rest.len() || rest[i] != '"' {
            continue;
        }
        i += 1;
        let mut path = String::new();
        while i < rest.len() && rest[i] != '"' {
            path.push(rest[i]);
            i += 1;
        }
        i += 1;
        // The handler expression runs to the closing parenthesis of `.route(`.
        let mut depth = 0i32;
        let mut ident = String::new();
        let mut methods = Vec::new();
        while i < rest.len() {
            let c = rest[i];
            if c == '(' {
                if depth == 0
                    && matches!(ident.as_str(), "get" | "post" | "put" | "patch" | "delete")
                {
                    methods.push(ident.to_uppercase());
                }
                depth += 1;
                ident.clear();
            } else if c == ')' {
                if depth == 0 {
                    break;
                }
                depth -= 1;
                ident.clear();
            } else if c.is_alphanumeric() || c == '_' {
                ident.push(c);
            } else {
                // `::` in a path (`axum::routing::post(`) starts a new segment; so does anything
                // else that is not part of a name.
                ident.clear();
            }
            i += 1;
        }
        found.push((path, methods));
    }
    found
}

fn source_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            source_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_route_is_missing_from_the_matrix() {
    let mut files = Vec::new();
    source_files(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    let mut scanned: Vec<(String, RouteSig)> = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (path, methods) in scan_routes(&text) {
            for method in methods {
                scanned.push((
                    path.clone(),
                    RouteSig {
                        segments: segments(&path),
                        method,
                    },
                ));
            }
        }
    }
    assert!(
        scanned.len() > 40,
        "the scanner found only {} routes; has the router moved?",
        scanned.len()
    );

    let table: Vec<RouteSig> = rows()
        .iter()
        .map(|r| RouteSig {
            segments: segments(r.path),
            method: r.method.as_str().to_owned(),
        })
        .collect();

    // A router declares a path relative to where it is mounted, so a declared path matches a table
    // row whose path ends with it. A bare "/" is a mount point: it means the collection itself.
    let is_mount = |segs: &[String]| matches!(segs, [v, c] if v == "v1" && matches!(c.as_str(), "courses" | "videos" | "recordings" | "workspaces" | "me"));
    let covers = |declared: &RouteSig, row: &RouteSig| {
        declared.method == row.method
            && if declared.segments.is_empty() {
                is_mount(&row.segments)
            } else {
                row.segments.ends_with(&declared.segments)
            }
    };

    let uncovered: Vec<String> = scanned
        .iter()
        .filter(|(_, declared)| !table.iter().any(|row| covers(declared, row)))
        .map(|(path, declared)| format!("{} {path}", declared.method))
        .collect();
    assert!(
        uncovered.is_empty(),
        "routes with no row in the authorization matrix (add one, and choose who may call it):\n{}",
        uncovered.join("\n")
    );

    let stale: Vec<String> = table
        .iter()
        .filter(|row| !scanned.iter().any(|(_, declared)| covers(declared, row)))
        .map(|row| format!("{} /{}", row.method, row.segments.join("/")))
        .collect();
    assert!(
        stale.is_empty(),
        "matrix rows for routes that no longer exist:\n{}",
        stale.join("\n")
    );
}

#[test]
fn every_matrix_route_has_an_ingress_policy_or_is_a_probe() {
    for route in rows() {
        let path = route.path.split('?').next().unwrap();
        let policy = zeno_api::ratelimit::ingress_policy(&route.method, path);
        if matches!(path, "/health" | "/ready") {
            assert!(policy.is_none(), "probe has a limiter: {path}");
        } else {
            let policy = policy.unwrap_or_else(|| panic!("missing route budget: {path}"));
            assert!(policy.rule.limit > 0 && !policy.rule.window.is_zero());
        }
    }
}

#[test]
fn the_scanner_understands_the_shapes_the_routers_use() {
    let source = r#"
        Router::new()
            .route("/", post(create).get(list))
            .route("/:id", axum::routing::patch(update).delete(remove))
            .route(
                "/:id/thumbnail",
                put(set).delete(clear).layer(images::upload_limit()),
            )
            .route("/:id/play", axum::routing::post(crate::playback::routes::start))
            .route("/health", get(|| async { "ok" }))
    "#;
    let found = scan_routes(source);
    let flat: Vec<(String, Vec<String>)> = found;
    assert_eq!(
        flat[0],
        ("/".to_owned(), vec!["POST".to_owned(), "GET".to_owned()])
    );
    assert_eq!(
        flat[1],
        (
            "/:id".to_owned(),
            vec!["PATCH".to_owned(), "DELETE".to_owned()]
        )
    );
    assert_eq!(
        flat[2],
        (
            "/:id/thumbnail".to_owned(),
            vec!["PUT".to_owned(), "DELETE".to_owned()]
        )
    );
    assert_eq!(flat[3], ("/:id/play".to_owned(), vec!["POST".to_owned()]));
    assert_eq!(flat[4], ("/health".to_owned(), vec!["GET".to_owned()]));
}
