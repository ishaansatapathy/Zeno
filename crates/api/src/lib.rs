//! Zeno HTTP API.

pub mod admin;
pub mod analytics;
pub mod auth;
pub mod billing;
pub mod catalog;
pub mod comments;
pub mod config;
pub mod coupons;
pub mod courses;
pub mod cursor;
pub mod enrollments;
pub mod error;
pub mod etag;
pub mod health;
pub mod httpcache;
pub mod images;
pub mod invoices;
pub mod ledger;
pub mod mail;
pub mod net;
pub mod observability;
pub mod openapi;
pub mod orders;
pub mod outbox;
pub mod payments;
pub mod payouts;
pub mod plans;
pub mod playback;
pub mod privacy;
pub mod profiles;
pub mod progress;
pub mod quota;
pub mod ratelimit;
pub mod reconcile;
pub mod recordings;
pub mod refunds;
pub mod secret;
pub mod security;
pub mod shares;
pub mod state;
pub mod usage;
pub mod videos;
pub mod views;
pub mod webhooks;
pub mod workspaces;

use std::time::Duration;

use axum::body::Body;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderName, Request, StatusCode};
use axum::middleware::{from_fn, from_fn_with_state};
use axum::Router;
use tower_http::classify::ServerErrorsFailureClass;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::{Level, Span};

use crate::state::AppState;

const MAX_BODY_BYTES: usize = 64 * 1024;
const REQUEST_ID_HEADER: &str = "x-request-id";

pub fn build_app(state: AppState) -> Router {
    let cors = security::cors(&state.config.client_origin, &state.config.extension_origins);
    let request_id = HeaderName::from_static(REQUEST_ID_HEADER);

    // One span per request carrying the request id, so every log line from handling it can be
    // tied together. Only the path is recorded: query strings and headers can hold secrets.
    let trace = TraceLayer::new_for_http()
        .make_span_with(|request: &Request<Body>| {
            let id = request
                .headers()
                .get(REQUEST_ID_HEADER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("-");
            tracing::info_span!(
                "http",
                method = %request.method(),
                path = %request.uri().path(),
                request_id = %id,
            )
        })
        .on_response(DefaultOnResponse::new().level(Level::INFO))
        .on_failure(
            |class: ServerErrorsFailureClass, latency: Duration, _span: &Span| match class {
                // Routes that are planned but unbuilt aren't incidents.
                ServerErrorsFailureClass::StatusCode(StatusCode::NOT_IMPLEMENTED) => {
                    tracing::debug!(?latency, "not implemented");
                }
                other => tracing::error!(%other, ?latency, "request failed"),
            },
        );

    Router::new()
        .merge(health::router())
        .nest("/v1/auth", auth::routes::router())
        .nest(
            "/v1/public",
            catalog::routes::router().layer(from_fn_with_state(
                (state.clone(), ratelimit::policies::PUBLIC_CATALOG),
                ratelimit::limit_by_address,
            )),
        )
        .nest("/v1/courses", courses::routes::router())
        .nest(
            "/v1/me",
            enrollments::routes::me_router()
                .merge(profiles::routes::me_router())
                .merge(progress::routes::me_router())
                .merge(quota::routes::me_router())
                .merge(plans::routes::me_router())
                .merge(usage::routes::me_router())
                .merge(privacy::routes::me_router()),
        )
        .nest("/v1/lessons", courses::lessons::routes::item_router())
        .nest("/v1/videos", videos::routes::router())
        .nest("/v1/recordings", recordings::routes::router())
        .nest("/v1/comments", comments::routes::router())
        .nest("/v1/workspaces", workspaces::routes::router())
        .nest("/v1/invites", workspaces::routes::invites_router())
        .nest(
            "/v1/s",
            shares::routes::public_router().layer(from_fn_with_state(
                (state.clone(), ratelimit::policies::SHARE_RESOLVE),
                ratelimit::limit_by_address,
            )),
        )
        .nest("/v1/play", playback::routes::router())
        .merge(coupons::routes::router())
        .merge(invoices::routes::router())
        .merge(ledger::routes::router())
        .merge(payouts::routes::router())
        .merge(orders::routes::router())
        .merge(refunds::routes::router())
        .merge(webhooks::routes::router())
        .merge(analytics::routes::router())
        .merge(admin::routes::router())
        .route_layer(from_fn_with_state(state.clone(), ratelimit::limit_ingress))
        .layer(from_fn(observability::record_http))
        .layer(from_fn_with_state(
            state.clone(),
            security::require_same_origin,
        ))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(cors)
        .layer(PropagateRequestIdLayer::new(request_id.clone()))
        .layer(trace)
        .layer(SetRequestIdLayer::new(request_id, MakeRequestUuid))
        .with_state(state)
}
