use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{Duration, Utc};
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeno_core::model::Role;

use crate::auth::audit::{self, Event, Kind};
use crate::auth::google::claims::{self, GoogleIdentity};
use crate::auth::google::repo::{self as google_repo, IdentityRow, NewFlow, NewPending};
use crate::auth::google::Google;
use crate::auth::limits::{self, HOUR};
use crate::auth::repo::{self, UserRow};
use crate::auth::service::{self, Authenticated, ClientContext};
use crate::auth::{emails, revocation, tokens};
use crate::error::ApiError;
use crate::outbox;
use crate::state::AppState;

/// Where a sign-in goes when it was not sent anywhere in particular.
pub const DEFAULT_NEXT: &str = "/library";
pub const SETTINGS_PATH: &str = "/settings";
/// The web app's page where someone new to Zeno finishes the account Google started.
pub const FINISH_SIGNUP_PATH: &str = "/register/google";
pub const FLOW_MINUTES: i64 = 10;
pub const PENDING_MINUTES: i64 = 15;
const MAX_NEXT_BYTES: usize = 512;
const MAX_STATE_BYTES: usize = 128;
const MAX_CODE_BYTES: usize = 2048;
/// Tries to connect Google from Settings an hour, right password or wrong: whoever holds the session is guessing it
/// otherwise.
const CONNECT_LIMIT: u64 = 5;

/// Where to go after signing in: a path on the web app itself, or the library. Never another site, and never back
/// into the API.
pub fn safe_next(raw: Option<&str>) -> String {
    match raw {
        Some(path)
            if path.starts_with('/')
                && !path.starts_with("//")
                && !path.starts_with("/v1")
                && path.len() <= MAX_NEXT_BYTES
                && !path.contains('\\')
                && !path.chars().any(|c| c.is_control() || c.is_whitespace()) =>
        {
            path.to_owned()
        }
        _ => DEFAULT_NEXT.to_owned(),
    }
}

/// Why a Google sign-in ended without one. The code goes to the web app in the address, and it says what happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The person chose not to sign in on Google's page.
    Cancelled,
    /// The attempt is not on file any more: too slow, used already, or finished in another browser.
    Expired,
    /// Google did not trade the code, or its answer did not hold up.
    Failed,
    /// Google has not verified the address, and no account knows this Google account yet.
    Unverified,
    /// An account has this address, and Google does not answer for the mailbox: sign in with the password first.
    LinkRequired,
    Restricted,
    /// Connecting from Settings: that Google account signs in to another Zeno account.
    InUse,
    /// Connecting from Settings: this account already has a Google account.
    AlreadyConnected,
    /// Google sign-in is not set up on this server.
    Unavailable,
    TooMany,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::Cancelled => "google_cancelled",
            Refusal::Expired => "google_expired",
            Refusal::Failed => "google_failed",
            Refusal::Unverified => "google_unverified",
            Refusal::LinkRequired => "google_link_required",
            Refusal::Restricted => "account_restricted",
            Refusal::InUse => "google_in_use",
            Refusal::AlreadyConnected => "google_already_connected",
            Refusal::Unavailable => "google_unavailable",
            Refusal::TooMany => "too_many_attempts",
        }
    }
}

/// Every code a sign-in can come back to the web app with, for the document and the web app's messages.
pub const REFUSAL_CODES: &[&str] = &[
    "google_cancelled",
    "google_expired",
    "google_failed",
    "google_unverified",
    "google_link_required",
    "account_restricted",
    "google_in_use",
    "google_already_connected",
    "google_unavailable",
    "too_many_attempts",
];

/// The sign-in page, telling what went wrong, and where the person was going.
pub fn login_error(origin: &str, refusal: Refusal, next: &str) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("error", refusal.code());
    if next != DEFAULT_NEXT {
        query.append_pair("next", next);
    }
    format!("{origin}/login?{}", query.finish())
}

/// Where the browser lands once Google has sent it back.
pub enum Landing {
    SignedIn {
        auth: Box<Authenticated>,
        next: String,
    },
    /// Google knows the person and Zeno does not yet: the web app asks their age and what Zeno is for.
    FinishSignup { token: String },
    /// Google was connected to the signed-in account from Settings.
    Connected,
    Refused {
        refusal: Refusal,
        from_settings: bool,
        next: String,
    },
}

impl Landing {
    pub fn location(&self, origin: &str) -> String {
        match self {
            Landing::SignedIn { next, .. } => format!("{origin}{next}"),
            Landing::FinishSignup { .. } => format!("{origin}{FINISH_SIGNUP_PATH}"),
            Landing::Connected => format!("{origin}{SETTINGS_PATH}?google=connected"),
            Landing::Refused {
                refusal,
                from_settings: true,
                ..
            } => format!("{origin}{SETTINGS_PATH}?google={}", refusal.code()),
            Landing::Refused { refusal, next, .. } => login_error(origin, *refusal, next),
        }
    }
}

fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buffer);
    URL_SAFE_NO_PAD.encode(buffer)
}

/// PKCE's S256 challenge for `verifier`.
pub fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub struct Begun {
    /// Goes in the browser's cookie, and comes back in the address.
    pub state: String,
    /// Google's sign-in page, asked to send the browser back with a code.
    pub url: String,
}

/// Records a sign-in on its way to Google and says where to send the browser.
pub async fn begin(
    state: &AppState,
    google: &Google,
    next: &str,
    link_user_id: Option<Uuid>,
) -> Result<Begun, ApiError> {
    let flow_state = random_token(32);
    // 43 characters, the shortest verifier PKCE allows, from 256 random bits.
    let verifier = random_token(32);
    let nonce = random_token(24);
    google_repo::insert_flow(
        &state.db,
        &NewFlow {
            state_hash: &tokens::hash_opaque_token(&flow_state),
            code_verifier: &verifier,
            nonce: &nonce,
            next_path: next,
            link_user_id,
            expires_at: Utc::now() + Duration::minutes(FLOW_MINUTES),
        },
    )
    .await?;
    let mut url = url::Url::parse(&google.auth_url).map_err(anyhow::Error::from)?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &google.client_id)
        .append_pair("redirect_uri", &google.redirect_uri)
        .append_pair("scope", "openid email profile")
        .append_pair("state", &flow_state)
        .append_pair("nonce", &nonce)
        .append_pair("code_challenge", &challenge(&verifier))
        .append_pair("code_challenge_method", "S256")
        // Always ask which account: someone signed in to Google as a colleague should not become them here.
        .append_pair("prompt", "select_account");
    Ok(Begun {
        state: flow_state,
        url: url.into(),
    })
}

/// What Google put in the address it sent the browser back to.
#[derive(Debug, Default)]
pub struct Callback {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

impl Callback {
    pub fn parse(query: Option<&str>) -> Self {
        let mut found = Self::default();
        for (key, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
            let slot = match key.as_ref() {
                "code" => &mut found.code,
                "state" => &mut found.state,
                "error" => &mut found.error,
                _ => continue,
            };
            // Given twice, neither is believed.
            *slot = match slot {
                Some(_) => Some(String::new()),
                None => Some(value.into_owned()),
            };
        }
        found
    }
}

enum Problem {
    Refused(Refusal),
    Broken(ApiError),
}

impl From<sqlx::Error> for Problem {
    fn from(err: sqlx::Error) -> Self {
        Problem::Broken(err.into())
    }
}

impl From<ApiError> for Problem {
    fn from(err: ApiError) -> Self {
        match err {
            ApiError::Forbidden {
                code: "account_restricted",
                ..
            } => Problem::Refused(Refusal::Restricted),
            other => Problem::Broken(other),
        }
    }
}

/// Finishes the sign-in Google sent the browser back from. Nothing here fails as an error page: whatever happens,
/// the browser is sent somewhere the web app can say what happened.
pub async fn finish(
    state: &AppState,
    google: &Google,
    cookie: Option<&str>,
    callback: &Callback,
    ctx: &ClientContext,
) -> Landing {
    let refused = |refusal| Landing::Refused {
        refusal,
        from_settings: false,
        next: DEFAULT_NEXT.to_owned(),
    };
    // The state comes back in the address and in this browser's cookie. A link opened in another browser, or one an
    // attacker sends with their own code in it to sign someone in as the attacker, matches no cookie.
    let Some(returned) = callback
        .state
        .as_deref()
        .filter(|s| !s.is_empty() && s.len() <= MAX_STATE_BYTES)
    else {
        return refused(Refusal::Expired);
    };
    if !cookie.is_some_and(|cookie| claims::same(cookie, returned)) {
        return refused(Refusal::Expired);
    }
    let flow = match google_repo::take_flow(&state.db, &tokens::hash_opaque_token(returned)).await {
        Ok(Some(flow)) if flow.live => flow,
        Ok(_) => return refused(Refusal::Expired),
        Err(err) => {
            tracing::error!(error = ?err, "could not read a Google sign-in");
            return refused(Refusal::Failed);
        }
    };
    let from_settings = flow.link_user_id.is_some();
    let stop = |refusal| Landing::Refused {
        refusal,
        from_settings,
        next: flow.next_path.clone(),
    };
    if let Some(error) = callback.error.as_deref() {
        return stop(if error == "access_denied" {
            Refusal::Cancelled
        } else {
            Refusal::Failed
        });
    }
    let Some(code) = callback
        .code
        .as_deref()
        .filter(|c| !c.is_empty() && c.len() <= MAX_CODE_BYTES)
    else {
        return stop(Refusal::Failed);
    };
    let token = match google
        .tokens
        .exchange(code, &flow.code_verifier, &google.redirect_uri)
        .await
    {
        Ok(token) => token,
        Err(err) => {
            tracing::warn!(error = %err, "Google did not trade the sign-in code");
            return stop(Refusal::Failed);
        }
    };
    let identity = match claims::verify(
        &token,
        &google.client_id,
        &flow.nonce,
        Utc::now().timestamp(),
    ) {
        Ok(identity) => identity,
        Err(err) => {
            tracing::warn!(error = %err, "refused Google's ID token");
            return stop(Refusal::Failed);
        }
    };
    let outcome = match flow.link_user_id {
        Some(user_id) => connect(state, user_id, &identity, ctx)
            .await
            .map(|()| Landing::Connected),
        None => sign_in(state, &identity, &flow.next_path, ctx).await,
    };
    match outcome {
        Ok(landing) => landing,
        Err(Problem::Refused(refusal)) => stop(refusal),
        Err(Problem::Broken(err)) => {
            tracing::error!(error = ?err, "Google sign-in failed");
            stop(Refusal::Failed)
        }
    }
}

fn refused_event(ctx: &ClientContext, user: Option<Uuid>, email: Option<&str>) -> Event {
    let event = Event::new(Kind::GoogleRefused, ctx).maybe_user(user);
    match email {
        Some(email) => event.email(email),
        None => event,
    }
}

async fn sign_in(
    state: &AppState,
    identity: &GoogleIdentity,
    next: &str,
    ctx: &ClientContext,
) -> Result<Landing, Problem> {
    // Someone who has signed in with this Google account before, whatever address it has now.
    if let Some(known) = google_repo::find_identity(&state.db, &identity.subject).await? {
        let user = repo::find_user_by_id(&state.db, known.user_id)
            .await?
            .ok_or(Problem::Refused(Refusal::Failed))?;
        google_repo::touch_identity(&state.db, &identity.subject, identity.verified_email())
            .await?;
        return signed_in(state, user, next, ctx).await;
    }
    // From here on the address decides, so it has to be one Google verified.
    let Some(email) = identity.verified_email() else {
        audit::record(state, refused_event(ctx, None, identity.email.as_deref()));
        return Err(Problem::Refused(Refusal::Unverified));
    };
    match repo::find_user_by_email(&state.db, email).await? {
        Some(user) if identity.vouches_for_address() => {
            let user = connect_by_address(state, user, identity, ctx).await?;
            signed_in(state, user, next, ctx).await
        }
        Some(user) => {
            audit::record(state, refused_event(ctx, Some(user.id), Some(email)));
            Err(Problem::Refused(Refusal::LinkRequired))
        }
        None => {
            let token = tokens::generate_opaque_token();
            google_repo::insert_pending(
                &state.db,
                &NewPending {
                    token_hash: &tokens::hash_opaque_token(&token),
                    subject: &identity.subject,
                    email,
                    name: identity.name.as_deref(),
                    next_path: next,
                    expires_at: Utc::now() + Duration::minutes(PENDING_MINUTES),
                },
            )
            .await?;
            Ok(Landing::FinishSignup { token })
        }
    }
}

async fn signed_in(
    state: &AppState,
    user: UserRow,
    next: &str,
    ctx: &ClientContext,
) -> Result<Landing, Problem> {
    // Every account Google signs in to has a verified address (see `connect_by_address` and `complete`). One without
    // would be signed out at its first refresh, so it is not let in half-way.
    if user.email_verified_at.is_none() {
        return Err(Problem::Refused(Refusal::Failed));
    }
    let user_id = user.id;
    let auth = service::start_session(state, user, ctx).await?;
    audit::record(state, Event::new(Kind::GoogleSignIn, ctx).user(user_id));
    Ok(Landing::SignedIn {
        auth: Box::new(auth),
        next: next.to_owned(),
    })
}

/// Google answers for the mailbox of an existing account, so whoever holds the mailbox may have the account, as a
/// password reset sent there would give them. If nobody ever verified the account, whoever registered it never
/// proved they hold the address: their password goes, and the address is verified now.
async fn connect_by_address(
    state: &AppState,
    user: UserRow,
    identity: &GoogleIdentity,
    ctx: &ClientContext,
) -> Result<UserRow, Problem> {
    let mut tx = state.db.begin().await?;
    if !repo::lock_active_user(&mut tx, user.id).await? {
        return Err(Problem::Refused(Refusal::Restricted));
    }
    if google_repo::identity_of_user(&mut *tx, user.id)
        .await?
        .is_some()
    {
        // Another Google account signs in here already (the address moved to a new Google account, say). The person
        // signs in the way they did before and changes it in Settings.
        audit::record(
            state,
            refused_event(ctx, Some(user.id), identity.verified_email()),
        );
        return Err(Problem::Refused(Refusal::LinkRequired));
    }
    let claimed = repo::claim_unverified(&mut *tx, user.id).await?;
    let mut families = Vec::new();
    if claimed {
        families = repo::revoke_user_sessions(&mut *tx, user.id).await?;
        crate::playback::repo::end_all_for_user(&mut *tx, user.id, "password_reset").await?;
        crate::enrollments::repo::accept_invites_for_user(&mut tx, user.id).await?;
    }
    if !google_repo::insert_identity(
        &mut tx,
        user.id,
        &identity.subject,
        identity.verified_email(),
    )
    .await?
    {
        // Another sign-in with this Google account got there in the same instant.
        return Err(Problem::Refused(Refusal::Failed));
    }
    tx.commit().await?;
    for family_id in families {
        revocation::mark_revoked(&*state.counters, family_id).await;
    }
    audit::record(state, Event::new(Kind::GoogleConnected, ctx).user(user.id));
    if claimed {
        audit::record(state, Event::new(Kind::EmailVerified, ctx).user(user.id));
    } else {
        notify_connected(state, &user, identity.verified_email());
    }
    repo::find_user_by_id(&state.db, user.id)
        .await?
        .ok_or(Problem::Refused(Refusal::Failed))
}

/// Connects the Google account to the account that asked from Settings.
async fn connect(
    state: &AppState,
    user_id: Uuid,
    identity: &GoogleIdentity,
    ctx: &ClientContext,
) -> Result<(), Problem> {
    let mut tx = state.db.begin().await?;
    if !repo::lock_active_user(&mut tx, user_id).await? {
        return Err(Problem::Refused(Refusal::Restricted));
    }
    if let Some(known) = google_repo::find_identity(&mut *tx, &identity.subject).await? {
        return if known.user_id == user_id {
            Ok(())
        } else {
            Err(Problem::Refused(Refusal::InUse))
        };
    }
    if google_repo::identity_of_user(&mut *tx, user_id)
        .await?
        .is_some()
    {
        return Err(Problem::Refused(Refusal::AlreadyConnected));
    }
    if !google_repo::insert_identity(
        &mut tx,
        user_id,
        &identity.subject,
        identity.verified_email(),
    )
    .await?
    {
        return Err(Problem::Refused(Refusal::InUse));
    }
    tx.commit().await?;
    audit::record(state, Event::new(Kind::GoogleConnected, ctx).user(user_id));
    if let Some(user) = repo::find_user_by_id(&state.db, user_id).await? {
        notify_connected(state, &user, identity.verified_email());
    }
    Ok(())
}

/// Tells the account's own address that Google can now sign in to it: if it was not its person, they know to act.
fn notify_connected(state: &AppState, user: &UserRow, google_email: Option<&str>) {
    let Some(to) = user.email.clone() else {
        return;
    };
    let email = emails::google_connected(
        &to,
        google_email,
        &format!("{}{SETTINGS_PATH}", state.config.client_origin),
    );
    service::defer(state, "google connected notice", move |state| async move {
        outbox::enqueue(&state, email, Duration::days(1)).await?;
        Ok(())
    });
}

pub(crate) fn no_pending() -> ApiError {
    ApiError::Http {
        status: axum::http::StatusCode::NOT_FOUND,
        code: "no_pending_signup",
        message: "Nothing is waiting to be finished. Continue with Google again.".into(),
    }
}

/// The Google sign-up waiting behind `token`, if it still is.
pub async fn pending(
    state: &AppState,
    token: Option<&str>,
) -> Result<google_repo::PendingRow, ApiError> {
    let token = token.ok_or_else(no_pending)?;
    google_repo::peek_pending(&state.db, &tokens::hash_opaque_token(token))
        .await?
        .ok_or_else(no_pending)
}

pub struct CompleteInput {
    pub name: String,
    pub role: Role,
}

/// Makes the account a Google sign-up was waiting for, and signs it in. Returns where to go next.
pub async fn complete(
    state: &AppState,
    token: Option<&str>,
    input: CompleteInput,
    ctx: &ClientContext,
) -> Result<(Authenticated, String), ApiError> {
    let token = token.ok_or_else(no_pending)?;
    let mut tx = state.db.begin().await?;
    let pending = google_repo::take_pending(&mut *tx, &tokens::hash_opaque_token(token))
        .await?
        .ok_or_else(no_pending)?;
    // The same Google account finished in another tab first: that account is theirs.
    if let Some(known) = google_repo::find_identity(&mut *tx, &pending.subject).await? {
        tx.commit().await?;
        let user = repo::find_user_by_id(&state.db, known.user_id)
            .await?
            .ok_or_else(no_pending)?;
        let user_id = user.id;
        let auth = service::start_session(state, user, ctx).await?;
        audit::record(state, Event::new(Kind::GoogleSignIn, ctx).user(user_id));
        return Ok((auth, pending.next_path));
    }
    let taken = || ApiError::Http {
        status: axum::http::StatusCode::CONFLICT,
        code: "email_taken",
        message: "An account with this email already exists. Sign in instead.".into(),
    };
    // Rolling back (by returning) keeps the pending sign-up, so signing in from here still works.
    let user =
        repo::insert_user_without_password(&mut *tx, &input.name, &pending.email, input.role)
            .await?
            .ok_or_else(taken)?;
    if !google_repo::insert_identity(&mut tx, user.id, &pending.subject, Some(&pending.email))
        .await?
    {
        return Err(taken());
    }
    crate::enrollments::repo::accept_invites_for_user(&mut tx, user.id).await?;
    tx.commit().await?;
    audit::record(
        state,
        Event::new(Kind::SignedUp, ctx)
            .user(user.id)
            .email(&pending.email),
    );
    audit::record(state, Event::new(Kind::GoogleConnected, ctx).user(user.id));
    let user_id = user.id;
    let auth = service::start_session(state, user, ctx).await?;
    audit::record(state, Event::new(Kind::GoogleSignIn, ctx).user(user_id));
    Ok((auth, pending.next_path))
}

fn conflict(code: &'static str, message: &str) -> ApiError {
    ApiError::Http {
        status: axum::http::StatusCode::CONFLICT,
        code,
        message: message.into(),
    }
}

/// Starts connecting Google to a signed-in account. The password is asked for again: a session someone else holds
/// must not be enough to give them a way in that outlives it.
pub async fn begin_connect(
    state: &AppState,
    google: &Google,
    user_id: Uuid,
    password: String,
    ctx: &ClientContext,
) -> Result<Begun, ApiError> {
    limits::enforce(
        &*state.counters,
        &format!("google:connect:{user_id}"),
        CONNECT_LIMIT,
        HOUR,
    )
    .await?;
    let user = service::me(state, user_id).await?;
    if google_repo::identity_of_user(&state.db, user_id)
        .await?
        .is_some()
    {
        return Err(conflict(
            "google_already_connected",
            "A Google account is already connected. Disconnect it first.",
        ));
    }
    let right = state
        .passwords
        .verify(password, Some(user.password_hash.clone()))
        .await?;
    if !right {
        audit::record(state, refused_event(ctx, Some(user_id), None));
        return Err(ApiError::Http {
            status: axum::http::StatusCode::FORBIDDEN,
            code: "wrong_password",
            message: "That is not your current password.".into(),
        });
    }
    begin(state, google, SETTINGS_PATH, Some(user_id)).await
}

/// Disconnects Google. An account with no password keeps it: there would be no way left to sign in.
pub async fn disconnect(
    state: &AppState,
    user_id: Uuid,
    ctx: &ClientContext,
) -> Result<(), ApiError> {
    let user = service::me(state, user_id).await?;
    if google_repo::identity_of_user(&state.db, user_id)
        .await?
        .is_none()
    {
        return Ok(());
    }
    if user.password_hash.is_empty() {
        return Err(conflict(
            "password_required",
            "Set a password before you disconnect Google, or there would be no way to sign in.",
        ));
    }
    if google_repo::delete_identity(&state.db, user_id).await? {
        audit::record(
            state,
            Event::new(Kind::GoogleDisconnected, ctx).user(user_id),
        );
    }
    Ok(())
}

pub struct Connections {
    pub password: bool,
    pub google: Option<IdentityRow>,
}

pub async fn connections(state: &AppState, user_id: Uuid) -> Result<Connections, ApiError> {
    let user = service::me(state, user_id).await?;
    let google = google_repo::identity_of_user(&state.db, user_id).await?;
    Ok(Connections {
        password: !user.password_hash.is_empty(),
        google,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_paths_on_the_web_app_are_followed() {
        for good in ["/library", "/s/abc?t=1", "/courses/1#top", "/settings"] {
            assert_eq!(safe_next(Some(good)), good);
        }
        for bad in [
            None,
            Some(""),
            Some("library"),
            Some("//evil.example"),
            Some("/\\evil.example"),
            Some("https://evil.example"),
            Some("/v1/auth/google/start"),
            Some("/v1"),
            Some("/with space"),
            Some("/line\nbreak"),
        ] {
            assert_eq!(safe_next(bad), DEFAULT_NEXT, "{bad:?}");
        }
        assert_eq!(
            safe_next(Some(&format!("/{}", "a".repeat(600)))),
            DEFAULT_NEXT
        );
    }

    #[test]
    fn the_callback_believes_each_value_once() {
        let callback = Callback::parse(Some("code=4%2F0Ab&state=xyz&scope=email"));
        assert_eq!(callback.code.as_deref(), Some("4/0Ab"));
        assert_eq!(callback.state.as_deref(), Some("xyz"));
        assert_eq!(callback.error, None);
        let twice = Callback::parse(Some("state=a&state=b"));
        assert_eq!(twice.state.as_deref(), Some(""));
        assert!(Callback::parse(None).state.is_none());
    }

    #[test]
    fn refusals_send_the_browser_to_a_page_that_can_explain() {
        let origin = "https://zeno.test";
        assert_eq!(
            login_error(origin, Refusal::Cancelled, DEFAULT_NEXT),
            "https://zeno.test/login?error=google_cancelled"
        );
        assert_eq!(
            login_error(origin, Refusal::Expired, "/s/abc?t=1"),
            "https://zeno.test/login?error=google_expired&next=%2Fs%2Fabc%3Ft%3D1"
        );
        let from_settings = Landing::Refused {
            refusal: Refusal::InUse,
            from_settings: true,
            next: SETTINGS_PATH.into(),
        };
        assert_eq!(
            from_settings.location(origin),
            "https://zeno.test/settings?google=google_in_use"
        );
        for refusal in [
            Refusal::Cancelled,
            Refusal::Expired,
            Refusal::Failed,
            Refusal::Unverified,
            Refusal::LinkRequired,
            Refusal::Restricted,
            Refusal::InUse,
            Refusal::AlreadyConnected,
            Refusal::Unavailable,
            Refusal::TooMany,
        ] {
            assert!(REFUSAL_CODES.contains(&refusal.code()), "{refusal:?}");
        }
    }

    #[test]
    fn the_challenge_is_the_hash_of_the_verifier() {
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
