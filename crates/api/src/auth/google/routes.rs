use axum::extract::{RawQuery, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use axum_extra::extract::cookie::{Cookie, SameSite};
use axum_extra::extract::CookieJar;
use std::time::Duration;

use crate::auth::cookies;
use crate::auth::dto::UserResponse;
use crate::auth::extractor::{ApiJson, AuthUser, Client};
use crate::auth::google::dto::{
    CompleteGoogleSignupRequest, ConnectGoogleRequest, ConnectGoogleResponse, ConnectionsResponse,
    GoogleConnection, GoogleSignupResponse, PendingSignupResponse, ProvidersResponse,
};
use crate::auth::google::service::{
    self, Callback, Landing, Refusal, FLOW_MINUTES, PENDING_MINUTES,
};
use crate::auth::limits::{self, HOUR};
use crate::error::{ApiError, ErrorBody};
use crate::net::limit_bucket;
use crate::state::AppState;

/// Holds the state of a sign-in on its way through Google, for the callback to match.
pub const STATE_COOKIE: &str = "zeno_gs";
/// Holds the token of a Google sign-up waiting to be finished.
pub const PENDING_COOKIE: &str = "zeno_gp";
/// Both are only ever sent back to these routes.
pub const COOKIE_PATH: &str = "/v1/auth/google";
/// Sign-ins one network may start in ten minutes. Generous: a school's students sign in from one address at once.
const START_LIMIT: u64 = 120;
const START_WINDOW: Duration = Duration::from_secs(10 * 60);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/providers", get(providers))
        .route("/connections", get(connections))
        .route("/google", delete(disconnect))
        .route("/google/start", get(start))
        .route("/google/callback", get(callback))
        .route("/google/pending", get(pending))
        .route("/google/complete", post(complete))
        .route("/google/connect", post(connect))
}

fn flow_cookie(name: &'static str, value: String, minutes: i64, secure: bool) -> Cookie<'static> {
    Cookie::build((name, value))
        .http_only(true)
        .secure(secure)
        .same_site(SameSite::Lax)
        .path(COOKIE_PATH)
        .max_age(time::Duration::minutes(minutes))
        .build()
}

fn without(jar: CookieJar, name: &'static str, secure: bool) -> CookieJar {
    jar.add(flow_cookie(name, String::new(), 0, secure))
}

/// A trip somewhere else that no cache keeps and that tells the next page nothing about the address it came from
/// (the callback's address holds Google's code).
fn go(jar: CookieJar, location: &str) -> Response {
    (
        jar,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        Redirect::to(location),
    )
        .into_response()
}

fn query_value(query: Option<&str>, name: &str) -> Option<String> {
    let mut values = url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
        .filter(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned());
    match (values.next(), values.next()) {
        (Some(value), None) => Some(value),
        _ => None,
    }
}

fn unavailable() -> ApiError {
    ApiError::Http {
        status: StatusCode::NOT_FOUND,
        code: "google_unavailable",
        message: "Signing in with Google is not set up here.".into(),
    }
}

/// Which ways to sign in this server offers besides an email and a password.
#[utoipa::path(
    get,
    path = "/v1/auth/providers",
    tag = "auth",
    responses(
        (status = 200, description = "What the sign-in page can offer.", body = ProvidersResponse),
    )
)]
pub(crate) async fn providers(State(state): State<AppState>) -> Json<ProvidersResponse> {
    Json(ProvidersResponse {
        google: state.google.is_some(),
    })
}

/// How the signed-in account can be signed in to: with a password, with Google, or both.
#[utoipa::path(
    get,
    path = "/v1/auth/connections",
    tag = "auth",
    security(("session" = [])),
    responses(
        (status = 200, description = "The account's ways in.", body = ConnectionsResponse),
        (status = 401, description = "`unauthenticated`", body = ErrorBody),
    )
)]
pub(crate) async fn connections(
    State(state): State<AppState>,
    user: AuthUser,
) -> Result<Json<ConnectionsResponse>, ApiError> {
    let found = service::connections(&state, user.id).await?;
    Ok(Json(ConnectionsResponse {
        password: found.password,
        google: found.google.map(|identity| GoogleConnection {
            email: identity.email,
            connected_at: identity.created_at,
            last_used_at: identity.last_used_at,
        }),
    }))
}

/// Sends the browser to Google to sign in. Open it as a page (a link or `location.assign`), never with `fetch`.
///
/// Comes back through `GET /v1/auth/google/callback` to `next`, or to `/login?error=<code>` when it cannot start:
/// `google_unavailable` (not set up here), `too_many_attempts`, or `google_failed`.
#[utoipa::path(
    get,
    path = "/v1/auth/google/start",
    tag = "auth",
    params(("next" = Option<String>, Query, description = "A path on the web app to go to once signed in. Anything else is ignored: the library.")),
    responses(
        (status = 303, description = "To Google's sign-in page, or to the web app's sign-in page saying why not.", headers(
            ("Location" = String, description = "Where the browser goes."),
            ("Set-Cookie" = String, description = "`zeno_gs`, the state Google's answer must match; HttpOnly, SameSite=Lax, ten minutes."),
        )),
    )
)]
pub(crate) async fn start(
    State(state): State<AppState>,
    Client(ctx): Client,
    RawQuery(query): RawQuery,
    jar: CookieJar,
) -> Response {
    let origin = state.config.client_origin.clone();
    let next = service::safe_next(query_value(query.as_deref(), "next").as_deref());
    let refuse = |jar, refusal| go(jar, &service::login_error(&origin, refusal, &next));
    let Some(google) = state.google.clone() else {
        return refuse(jar, Refusal::Unavailable);
    };
    let key = format!("google:start:ip:{}", limit_bucket(ctx.ip));
    match limits::hit(&*state.counters, &key, START_LIMIT, START_WINDOW).await {
        Ok(None) => {}
        Ok(Some(_)) => return refuse(jar, Refusal::TooMany),
        Err(_) => return refuse(jar, Refusal::Unavailable),
    }
    match service::begin(&state, &google, &next, None).await {
        Ok(begun) => {
            let cookie = flow_cookie(
                STATE_COOKIE,
                begun.state,
                FLOW_MINUTES,
                state.config.cookie_secure,
            );
            go(jar.add(cookie), &begun.url)
        }
        Err(err) => {
            tracing::error!(error = ?err, "could not start a Google sign-in");
            refuse(jar, Refusal::Failed)
        }
    }
}

/// Where Google sends the browser back. Never called by a page.
///
/// Signed in, the browser goes to where the sign-in was started for. Someone new to Zeno goes to `/register/google`
/// to finish their account. Connecting from Settings, it goes to `/settings?google=connected`. Otherwise it goes to
/// `/login?error=<code>` (or `/settings?google=<code>`), where `code` is one of `google_cancelled`, `google_expired`,
/// `google_failed`, `google_unverified`, `google_link_required`, `account_restricted`, `google_in_use`,
/// `google_already_connected`, `google_unavailable` or `too_many_attempts`.
#[utoipa::path(
    get,
    path = "/v1/auth/google/callback",
    tag = "auth",
    params(
        ("code" = Option<String>, Query, description = "Google's one-time code."),
        ("state" = Option<String>, Query, description = "Must match this browser's `zeno_gs` cookie."),
        ("error" = Option<String>, Query, description = "Set by Google instead of a code: `access_denied` when the person said no."),
    ),
    responses(
        (status = 303, description = "Back into the web app.", headers(
            ("Location" = String, description = "Where the browser goes."),
            ("Set-Cookie" = String, description = "`zeno_gs` cleared; when signed in, `zeno_at` and `zeno_rt`; when an account is to be finished, `zeno_gp` (fifteen minutes)."),
        )),
    )
)]
pub(crate) async fn callback(
    State(state): State<AppState>,
    Client(ctx): Client,
    RawQuery(query): RawQuery,
    jar: CookieJar,
) -> Response {
    let secure = state.config.cookie_secure;
    let origin = state.config.client_origin.clone();
    let cookie = jar.get(STATE_COOKIE).map(|c| c.value().to_owned());
    // Used or not, the attempt is over.
    let jar = without(jar, STATE_COOKIE, secure);
    let Some(google) = state.google.clone() else {
        return go(
            jar,
            &service::login_error(&origin, Refusal::Unavailable, service::DEFAULT_NEXT),
        );
    };
    let landing = service::finish(
        &state,
        &google,
        cookie.as_deref(),
        &Callback::parse(query.as_deref()),
        &ctx,
    )
    .await;
    let location = landing.location(&origin);
    match landing {
        Landing::SignedIn { auth, .. } => go(cookies::set_session(jar, &auth, secure), &location),
        Landing::FinishSignup { token } => go(
            jar.add(flow_cookie(PENDING_COOKIE, token, PENDING_MINUTES, secure)),
            &location,
        ),
        Landing::Connected | Landing::Refused { .. } => go(jar, &location),
    }
}

/// The Google sign-up waiting to be finished in this browser, to fill in the form that finishes it.
#[utoipa::path(
    get,
    path = "/v1/auth/google/pending",
    tag = "auth",
    responses(
        (status = 200, description = "Waiting.", body = PendingSignupResponse),
        (status = 404, description = "`no_pending_signup`: nothing is waiting, or it took longer than fifteen minutes.", body = ErrorBody),
    )
)]
pub(crate) async fn pending(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<Json<PendingSignupResponse>, ApiError> {
    let token = jar.get(PENDING_COOKIE).map(|c| c.value().to_owned());
    let row = service::pending(&state, token.as_deref()).await?;
    Ok(Json(PendingSignupResponse {
        email: row.email,
        name: row.name,
    }))
}

/// Makes the account a Google sign-up was waiting for, and signs it in.
///
/// Counts against the same budget as `POST /v1/auth/register`: accounts one network may make in an hour. A request
/// from a browser with no sign-up waiting at all is turned away first, and costs nothing: it could not make one.
#[utoipa::path(
    post,
    path = "/v1/auth/google/complete",
    tag = "auth",
    request_body = CompleteGoogleSignupRequest,
    responses(
        (status = 200, description = "Made and signed in.", body = GoogleSignupResponse, headers(("Set-Cookie" = String, description = "`zeno_at` and `zeno_rt`; `zeno_gp` cleared."))),
        (status = 404, description = "`no_pending_signup`: nothing is waiting, or it took longer than fifteen minutes.", body = ErrorBody),
        (status = 409, description = "`email_taken`: an account with the address was made meanwhile. Sign in instead.", body = ErrorBody),
        (status = 422, description = "`validation_failed` (see `fields`) or `invalid_request`.", body = ErrorBody),
        (status = 429, description = "`too_many_requests`; wait `Retry-After` seconds.", body = ErrorBody, headers(("Retry-After" = u64, description = "Seconds until the budget is available again."))),
        (status = 503, description = "`unavailable`: the limiter is down, and this route fails closed.", body = ErrorBody),
    )
)]
pub(crate) async fn complete(
    State(state): State<AppState>,
    Client(ctx): Client,
    jar: CookieJar,
    ApiJson(body): ApiJson<CompleteGoogleSignupRequest>,
) -> Result<(CookieJar, Json<GoogleSignupResponse>), ApiError> {
    let token = jar
        .get(PENDING_COOKIE)
        .map(|c| c.value().to_owned())
        .ok_or_else(service::no_pending)?;
    limits::enforce(
        &*state.counters,
        &format!("register:ip:{}", limit_bucket(ctx.ip)),
        u64::from(state.config.register_limit_per_hour),
        HOUR,
    )
    .await?;
    let input = body.validate()?;
    let (auth, next) = service::complete(&state, Some(&token), input, &ctx).await?;
    let secure = state.config.cookie_secure;
    let jar = cookies::set_session(without(jar, PENDING_COOKIE, secure), &auth, secure);
    Ok((
        jar,
        Json(GoogleSignupResponse {
            user: UserResponse::from(&auth.user),
            next,
        }),
    ))
}

/// Starts connecting a Google account to the signed-in account. Send the browser to the `url` it answers with.
///
/// The password is asked for again, so that a session someone else holds is not enough to give them a way in that
/// outlives it. Five tries an hour. Google sends the browser back to `/settings?google=connected`, or to
/// `/settings?google=<code>` when it did not work.
#[utoipa::path(
    post,
    path = "/v1/auth/google/connect",
    tag = "auth",
    security(("session" = [])),
    request_body = ConnectGoogleRequest,
    responses(
        (status = 200, description = "On its way to Google.", body = ConnectGoogleResponse, headers(("Set-Cookie" = String, description = "`zeno_gs`, the state Google's answer must match."))),
        (status = 401, description = "`unauthenticated`", body = ErrorBody),
        (status = 403, description = "`wrong_password`, or `forbidden_origin`.", body = ErrorBody),
        (status = 404, description = "`google_unavailable`: signing in with Google is not set up here.", body = ErrorBody),
        (status = 409, description = "`google_already_connected`: disconnect the one there first.", body = ErrorBody),
        (status = 429, description = "`too_many_requests` (five tries an hour), with `Retry-After`.", body = ErrorBody, headers(("Retry-After" = u64, description = "Seconds until the budget is available again."))),
        (status = 503, description = "`unavailable`: fails closed.", body = ErrorBody),
    )
)]
pub(crate) async fn connect(
    State(state): State<AppState>,
    Client(ctx): Client,
    user: AuthUser,
    jar: CookieJar,
    ApiJson(body): ApiJson<ConnectGoogleRequest>,
) -> Result<(CookieJar, Json<ConnectGoogleResponse>), ApiError> {
    let google = state.google.clone().ok_or_else(unavailable)?;
    let begun =
        service::begin_connect(&state, &google, user.id, body.password.into_inner(), &ctx).await?;
    let cookie = flow_cookie(
        STATE_COOKIE,
        begun.state,
        FLOW_MINUTES,
        state.config.cookie_secure,
    );
    Ok((
        jar.add(cookie),
        Json(ConnectGoogleResponse { url: begun.url }),
    ))
}

/// Disconnects Google from the signed-in account. Safe to repeat.
#[utoipa::path(
    delete,
    path = "/v1/auth/google",
    tag = "auth",
    security(("session" = [])),
    responses(
        (status = 204, description = "Google no longer signs in to this account."),
        (status = 401, description = "`unauthenticated`", body = ErrorBody),
        (status = 409, description = "`password_required`: the account has no password, so Google is its only way in. Set one through the emailed reset link first.", body = ErrorBody),
    )
)]
pub(crate) async fn disconnect(
    State(state): State<AppState>,
    Client(ctx): Client,
    user: AuthUser,
) -> Result<StatusCode, ApiError> {
    service::disconnect(&state, user.id, &ctx).await?;
    Ok(StatusCode::NO_CONTENT)
}
