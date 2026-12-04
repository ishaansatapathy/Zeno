//! What the API reports about itself: request rate, latency and errors by route, and the state of the queues behind it.
//!
//! Two sources. A middleware records every request. A sampler reads the database every fifteen seconds for the things
//! only the database knows (how many jobs wait and for how long, how many mails are unsent, how many viewings are open,
//! how many account erasures are overdue). Nothing here puts an id, an address or a name in a label: a route is its
//! template, a status is a number, everything else is a fixed word. See `zeno_core::metrics`.

use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use axum::extract::{MatchedPath, Request};
use axum::middleware::Next;
use axum::response::Response;
use sqlx::PgPool;

const SAMPLE_EVERY: Duration = Duration::from_secs(15);

/// Every metric the Zeno services emit (the API, the key server and the worker). The alert rules and the dashboard may ask
/// only for these, and a test fails if they ask for anything else: a panel for a metric nobody records is a blank that
/// looks like a calm system.
pub const METRICS: &[&str] = &[
    "http_requests_total",
    "http_request_duration_seconds",
    "http_requests_in_flight",
    "db_pool_connections",
    "db_pool_max_connections",
    "jobs_pending",
    "jobs_oldest_pending_seconds",
    "jobs_failed_last_hour",
    "email_outbox_pending",
    "email_outbox_oldest_seconds",
    "playback_sessions_open",
    "account_erasures_overdue",
    "account_erasures_overdue_seconds",
    "rate_limit_rejections_total",
    "stream_limit_hits_total",
    "webhook_events_total",
    "key_requests_total",
    "key_request_duration_seconds",
    "worker_jobs_total",
    "worker_job_seconds",
    "worker_job_rejections_total",
    "zeno_build_info",
];

/// The route a request matched, as a template (`/v1/workspaces/:id`); `unmatched` when it matched nothing, so a scan of
/// made-up paths is one series, not a million.
pub fn route_label(matched: Option<&str>) -> String {
    matched.map_or_else(|| "unmatched".to_owned(), str::to_owned)
}

/// The methods a client can name, as a bounded set of words.
pub fn method_label(method: &axum::http::Method) -> &'static str {
    use axum::http::Method;
    match *method {
        Method::GET => "GET",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::HEAD => "HEAD",
        Method::OPTIONS => "OPTIONS",
        _ => "OTHER",
    }
}

/// Counts requests in flight, and gives the count back even when the client hangs up and the future is dropped.
struct InFlight;

impl InFlight {
    fn enter() -> Self {
        metrics::gauge!("http_requests_in_flight").increment(1.0);
        Self
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        metrics::gauge!("http_requests_in_flight").decrement(1.0);
    }
}

/// Records one request: how many, how long, and how they ended.
pub async fn record_http(request: Request, next: Next) -> Response {
    let method = method_label(request.method());
    let route = route_label(
        request
            .extensions()
            .get::<MatchedPath>()
            .map(MatchedPath::as_str),
    );
    let _in_flight = InFlight::enter();
    let started = Instant::now();
    let response = next.run(request).await;
    let elapsed = started.elapsed().as_secs_f64();
    metrics::counter!("http_requests_total", "method" => method, "route" => route.clone(), "status" => response.status().as_u16().to_string()).increment(1);
    metrics::histogram!("http_request_duration_seconds", "method" => method, "route" => route)
        .record(elapsed);
    response
}

/// Samples the database every fifteen seconds for as long as the process runs.
pub fn spawn_sampler(pool: PgPool) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(SAMPLE_EVERY);
        loop {
            ticker.tick().await;
            if let Err(err) = sample_once(&pool).await {
                tracing::warn!(error = ?err, "could not sample the database for metrics");
            }
        }
    });
}

/// The job kinds a sample has seen, so a kind whose queue drained is set back to zero instead of keeping its last value.
fn seen_kinds() -> &'static Mutex<BTreeSet<String>> {
    static SEEN: OnceLock<Mutex<BTreeSet<String>>> = OnceLock::new();
    SEEN.get_or_init(Default::default)
}

/// One sample. Public so a test can take one without waiting for the timer.
pub async fn sample_once(pool: &PgPool) -> Result<(), sqlx::Error> {
    let size = pool.size();
    let idle = u32::try_from(pool.num_idle()).unwrap_or(u32::MAX).min(size);
    metrics::gauge!("db_pool_connections", "state" => "idle").set(f64::from(idle));
    metrics::gauge!("db_pool_connections", "state" => "in_use").set(f64::from(size - idle));
    metrics::gauge!("db_pool_max_connections").set(f64::from(pool.options().get_max_connections()));

    // Only unfinished jobs are read, and the table has a partial index on exactly those.
    let queues: Vec<(String, i64, f64)> = sqlx::query_as(
        "select kind, count(*)::int8,
                coalesce(extract(epoch from now() - min(run_at) filter (where run_at <= now())), 0)::float8
         from jobs where completed_at is null and failed_at is null group by kind",
    )
    .fetch_all(pool)
    .await?;
    let mut current = BTreeSet::new();
    for (kind, pending, oldest) in queues {
        metrics::gauge!("jobs_pending", "kind" => kind.clone()).set(pending as f64);
        metrics::gauge!("jobs_oldest_pending_seconds", "kind" => kind.clone()).set(oldest.max(0.0));
        current.insert(kind);
    }
    {
        let mut seen = seen_kinds()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for gone in seen.difference(&current) {
            metrics::gauge!("jobs_pending", "kind" => gone.clone()).set(0.0);
            metrics::gauge!("jobs_oldest_pending_seconds", "kind" => gone.clone()).set(0.0);
        }
        seen.extend(current);
    }
    let failed: i64 = sqlx::query_scalar(
        "select count(*)::int8 from jobs where failed_at > now() - interval '1 hour'",
    )
    .fetch_one(pool)
    .await?;
    metrics::gauge!("jobs_failed_last_hour").set(failed as f64);

    let (unsent, unsent_age): (i64, f64) = sqlx::query_as(
        "select count(*)::int8, coalesce(extract(epoch from now() - min(created_at)), 0)::float8
         from email_outbox where sent_at is null and failed_at is null",
    )
    .fetch_one(pool)
    .await?;
    metrics::gauge!("email_outbox_pending").set(unsent as f64);
    metrics::gauge!("email_outbox_oldest_seconds").set(unsent_age.max(0.0));

    let open: i64 =
        sqlx::query_scalar("select count(*)::int8 from playback_sessions where ended_at is null")
            .fetch_one(pool)
            .await?;
    metrics::gauge!("playback_sessions_open").set(open as f64);

    // An account erasure that is past its date and not done is a promise to a person that is being broken.
    let (overdue, overdue_age): (i64, f64) = sqlx::query_as(
        "select count(*)::int8, coalesce(extract(epoch from now() - min(due_at)), 0)::float8
         from account_erasures where completed_at is null and due_at is not null and due_at <= now()",
    )
    .fetch_one(pool)
    .await?;
    metrics::gauge!("account_erasures_overdue").set(overdue as f64);
    metrics::gauge!("account_erasures_overdue_seconds").set(overdue_age.max(0.0));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matched_route_is_its_template_and_anything_else_is_one_word() {
        assert_eq!(
            route_label(Some("/v1/workspaces/:id")),
            "/v1/workspaces/:id"
        );
        assert_eq!(route_label(None), "unmatched");
    }

    #[test]
    fn only_known_methods_become_labels() {
        use axum::http::Method;
        assert_eq!(method_label(&Method::GET), "GET");
        assert_eq!(method_label(&Method::from_bytes(b"BREW").unwrap()), "OTHER");
    }
}
