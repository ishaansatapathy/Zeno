//! Request budgets: which routes are limited, by whom, how tightly, and what happens when the
//! counter store is down.
//!
//! Every limit is a named [`Policy`] so the numbers live in one place and show up in logs and
//! `429` responses. Two kinds of subject are used:
//!
//! * the **client address** for routes anyone can call (the public catalogue). Addresses are
//!   grouped (IPv6 by /64) and the budget is generous, because a college or a mobile carrier
//!   puts thousands of honest students behind one address;
//! * the **account** for signed-in actions, where the budget can be tight because it is per
//!   person.
//!
//! When the counter store is unreachable a policy either lets the request through (`Open`: the
//! catalogue should not go dark because Redis restarted) or refuses it with `503` (`Closed`:
//! for anything where an unlimited flood does real harm).

use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, MatchedPath, Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use uuid::Uuid;
use zeno_core::ratelimit::Rule;

use crate::error::ApiError;
use crate::net::{client_ip, limit_bucket};
use crate::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fail {
    /// Let the request through when the limiter cannot be consulted.
    Open,
    /// Refuse it (`503`).
    Closed,
}

#[derive(Debug, Clone, Copy)]
pub struct Policy {
    pub name: &'static str,
    pub rule: Rule,
    pub fail: Fail,
}

/// Every limit in the API.
pub mod policies {
    use super::{Fail, Policy};
    use zeno_core::ratelimit::Rule;

    /// Backstop per matched route and client network. Targeted handler budgets still apply.
    pub const INGRESS_READ: Policy = Policy {
        name: "ingress_read",
        rule: Rule::per_minute(3_000),
        fail: Fail::Open,
    };
    pub const INGRESS_WRITE: Policy = Policy {
        name: "ingress_write",
        rule: Rule::per_minute(1_200),
        fail: Fail::Open,
    };
    /// Part signing is bursty, especially when many creators share an uplink.
    pub const INGRESS_UPLOAD_PARTS: Policy = Policy {
        name: "ingress_upload_parts",
        rule: Rule::per_minute(12_000),
        fail: Fail::Open,
    };

    /// Browsing and searching, per client address.
    pub const PUBLIC_CATALOG: Policy = Policy {
        name: "public_catalog",
        rule: Rule::per_minute(120),
        fail: Fail::Open,
    };
    /// Starting playback, per account. A person has two screens and presses play a few times.
    pub const PLAY_START: Policy = Policy {
        name: "play_start",
        rule: Rule::per_minute(20),
        fail: Fail::Closed,
    };
    /// Playback heartbeats, per account: two screens at one per 30 s is four a minute.
    pub const HEARTBEAT: Policy = Policy {
        name: "heartbeat",
        rule: Rule::per_minute(30),
        fail: Fail::Open,
    };
    pub const PLAY_EVENTS: Policy = Policy {
        name: "play_events",
        rule: Rule::per_minute(12),
        fail: Fail::Closed,
    };
    /// Claiming a free course or any enrollment write, per account.
    pub const ENROLL: Policy = Policy {
        name: "enroll",
        rule: Rule::per_minute(20),
        fail: Fail::Closed,
    };
    /// Starting checkout, per account. Each call may cost a provider API call, and a person starts
    /// a handful at most.
    pub const CHECKOUT: Policy = Policy {
        name: "checkout",
        rule: Rule::per_minute(10),
        fail: Fail::Closed,
    };
    /// Making or changing recordings, per account. A person records a handful a day; a client
    /// that retries aggressively is slowed here instead of filling a library with duplicates.
    pub const RECORDING_WRITE: Policy = Policy {
        name: "recording_write",
        rule: Rule::per_minute(60),
        fail: Fail::Closed,
    };
    /// Looking up a share link, per client address. The answer is cacheable, so an edge absorbs
    /// most visits; this protects the origin from what gets through.
    pub const SHARE_RESOLVE: Policy = Policy {
        name: "share_resolve",
        rule: Rule::per_minute(300),
        fail: Fail::Open,
    };
    /// Starting to watch through a link, per client address. Open: a Redis outage should not
    /// stop people watching something that was shared with them.
    pub const SHARE_PLAY: Policy = Policy {
        name: "share_play",
        rule: Rule::per_minute(30),
        fail: Fail::Open,
    };
    /// Guessing a link's password, per link and client address. Each try costs a password hash,
    /// so it is counted before the hash is computed, and with no counter to count on, refused.
    pub const SHARE_PASSWORD: Policy = Policy {
        name: "share_password",
        rule: Rule::per_minute(10),
        fail: Fail::Closed,
    };
    /// Making and revoking links, per account.
    pub const SHARE_WRITE: Policy = Policy {
        name: "share_write",
        rule: Rule::per_minute(30),
        fail: Fail::Closed,
    };
    /// Webhook calls whose signature did not check out, per client address. Only failures are
    /// counted, so a flood of forgeries is turned away while the provider's real traffic is not
    /// limited at all.
    pub const WEBHOOK_REJECTED: Policy = Policy {
        name: "webhook_rejected",
        rule: Rule::per_minute(30),
        fail: Fail::Open,
    };
    /// A student asking for a refund, per account.
    pub const REFUND_REQUEST: Policy = Policy {
        name: "refund_request",
        rule: Rule::per_minute(5),
        fail: Fail::Closed,
    };
    /// A creator or admin deciding about refunds, per account. Each approval can cost a
    /// provider call.
    pub const REFUND_ACTION: Policy = Policy {
        name: "refund_action",
        rule: Rule::per_minute(20),
        fail: Fail::Closed,
    };
    /// A creator making or changing coupons, per account.
    pub const COUPON_WRITE: Policy = Policy {
        name: "coupon_write",
        rule: Rule::per_minute(30),
        fail: Fail::Closed,
    };
    /// Trying a coupon code (previewing or checking out with one), per account. Codes can be
    /// guessed, so guessing is slow.
    pub const COUPON_TRY: Policy = Policy {
        name: "coupon_try",
        rule: Rule::per_minute(20),
        fail: Fail::Closed,
    };
    /// Looking at one's own earnings, entries and payouts, per account.
    pub const EARNINGS_READ: Policy = Policy {
        name: "earnings_read",
        rule: Rule::per_minute(120),
        fail: Fail::Open,
    };
    /// Downloading an earnings export, per account. Each is a large query.
    pub const EARNINGS_EXPORT: Policy = Policy {
        name: "earnings_export",
        rule: Rule::per_minute(6),
        fail: Fail::Closed,
    };
    pub const PRIVACY_EXPORT: Policy = Policy {
        name: "privacy_export",
        rule: Rule::per_hour(6),
        fail: Fail::Closed,
    };
    pub const PRIVACY_ERASURE: Policy = Policy {
        name: "privacy_erasure",
        rule: Rule::per_hour(8),
        fail: Fail::Closed,
    };
    pub const CONSENT_WRITE: Policy = Policy {
        name: "consent_write",
        rule: Rule::per_minute(15),
        fail: Fail::Closed,
    };
    /// Asking for or cancelling a payout, per account.
    pub const PAYOUT_ACTION: Policy = Policy {
        name: "payout_action",
        rule: Rule::per_minute(10),
        fail: Fail::Closed,
    };
    /// An admin acting on money (paying out, adjusting, checking the book), per account.
    pub const ADMIN_ACTION: Policy = Policy {
        name: "admin_action",
        rule: Rule::per_minute(60),
        fail: Fail::Closed,
    };
    /// Reading one's own orders (a page polls while a payment settles), per account.
    pub const ORDER_READ: Policy = Policy {
        name: "order_read",
        rule: Rule::per_minute(120),
        fail: Fail::Open,
    };
    /// Reading the comments on a shared video, per client address. A page is read when somebody opens it and
    /// now and then while they watch.
    pub const COMMENT_READ: Policy = Policy {
        name: "comment_read",
        rule: Rule::per_minute(120),
        fail: Fail::Open,
    };
    /// Leaving or removing a comment, per account. A person writes a few a minute at most.
    pub const COMMENT_WRITE: Policy = Policy {
        name: "comment_write",
        rule: Rule::per_minute(10),
        fail: Fail::Closed,
    };
    /// Reading one's own progress, per account.
    pub const PROGRESS_READ: Policy = Policy {
        name: "progress_read",
        rule: Rule::per_minute(120),
        fail: Fail::Open,
    };
    pub const ANALYTICS_READ: Policy = Policy {
        name: "analytics_read",
        rule: Rule::per_minute(30),
        fail: Fail::Closed,
    };
    pub const STUDENT_WRITE: Policy = Policy {
        name: "student_write",
        rule: Rule::per_minute(30),
        fail: Fail::Closed,
    };
    pub const STUDENT_EXPORT: Policy = Policy {
        name: "student_export",
        rule: Rule::per_minute(3),
        fail: Fail::Closed,
    };
    pub const ADMIN_READ: Policy = Policy {
        name: "admin_read",
        rule: Rule::per_minute(60),
        fail: Fail::Closed,
    };
    pub const ADMIN_WRITE: Policy = Policy {
        name: "admin_write",
        rule: Rule::per_minute(15),
        fail: Fail::Closed,
    };

    /// Looking at one's workspaces, their people and their invitations, per account.
    pub const WORKSPACE_READ: Policy = Policy {
        name: "workspace_read",
        rule: Rule::per_minute(120),
        fail: Fail::Open,
    };
    /// Changing a workspace or who is in it, or answering an invitation, per account. A person does a few a minute.
    pub const WORKSPACE_WRITE: Policy = Policy {
        name: "workspace_write",
        rule: Rule::per_minute(30),
        fail: Fail::Closed,
    };

    /// Reading one's own storage use, per account. The library asks after every upload and delete.
    pub const STORAGE_READ: Policy = Policy {
        name: "storage_read",
        rule: Rule::per_minute(120),
        fail: Fail::Open,
    };
}

/// Probes stay independent of the limiter. HEAD uses the same budget as GET.
pub fn ingress_policy(method: &Method, route: &str) -> Option<Policy> {
    if matches!(route, "/health" | "/ready") || *method == Method::OPTIONS {
        return None;
    }
    Some(
        if *method == Method::POST && route.starts_with("/v1/videos/") && route.ends_with("/parts")
        {
            policies::INGRESS_UPLOAD_PARTS
        } else if matches!(*method, Method::GET | Method::HEAD) {
            policies::INGRESS_READ
        } else {
            policies::INGRESS_WRITE
        },
    )
}

/// Use Axum's route template, never the concrete URL or query, to keep budget keys bounded.
pub async fn limit_ingress(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let Some(route) = request.extensions().get::<MatchedPath>() else {
        return next.run(request).await;
    };
    let Some(policy) = ingress_policy(request.method(), route.as_str()) else {
        return next.run(request).await;
    };
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip());
    let address = limit_bucket(client_ip(
        request.headers(),
        peer,
        state.config.trusted_proxy_hops,
    ));
    let method = if *request.method() == Method::HEAD {
        &Method::GET
    } else {
        request.method()
    };
    let subject = format!("{method}:{}:{address}", route.as_str());
    match enforce(&state, &policy, &subject).await {
        Ok(()) => next.run(request).await,
        Err(error) => error.into_response(),
    }
}

fn refuse(retry_after_secs: u64) -> ApiError {
    ApiError::TooManyRequests { retry_after_secs }
}

/// Counts one request against `subject` under `policy`.
pub async fn enforce(state: &AppState, policy: &Policy, subject: &str) -> Result<(), ApiError> {
    let key = format!("{}:{subject}", policy.name);
    match state.limiter.check(&key, policy.rule).await {
        Ok(decision) if decision.allowed => Ok(()),
        Ok(decision) => {
            tracing::info!(policy = policy.name, "rate limit reached");
            metrics::counter!("rate_limit_rejections_total", "policy" => policy.name).increment(1);
            Err(refuse(
                decision.retry_after.as_secs_f64().ceil().max(1.0) as u64
            ))
        }
        Err(err) => match policy.fail {
            Fail::Open => {
                tracing::warn!(policy = policy.name, %err, "rate limiter down; letting the request through");
                Ok(())
            }
            Fail::Closed => {
                tracing::error!(policy = policy.name, %err, "rate limiter down; refusing the request");
                Err(ApiError::Unavailable("rate limiting is unavailable"))
            }
        },
    }
}

/// Counts one request against the caller's address (as `limit_by_address` does, for a single
/// handler that wants to count only some of its requests).
pub async fn enforce_address(
    state: &AppState,
    policy: &Policy,
    headers: &axum::http::HeaderMap,
    peer: Option<IpAddr>,
) -> Result<(), ApiError> {
    let ip = client_ip(headers, peer, state.config.trusted_proxy_hops);
    enforce(state, policy, &limit_bucket(ip)).await
}

pub async fn enforce_user(state: &AppState, policy: &Policy, user: Uuid) -> Result<(), ApiError> {
    enforce(state, policy, &user.to_string()).await
}

/// Middleware: `from_fn_with_state((state, policy), limit_by_address)` limits every route it
/// wraps by client address.
pub async fn limit_by_address(
    State((state, policy)): State<(AppState, Policy)>,
    request: Request,
    next: Next,
) -> Response {
    let peer: Option<IpAddr> = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| addr.ip());
    let ip = client_ip(request.headers(), peer, state.config.trusted_proxy_hops);
    match enforce(&state, &policy, &limit_bucket(ip)).await {
        Ok(()) => next.run(request).await,
        Err(err) => err.into_response(),
    }
}
