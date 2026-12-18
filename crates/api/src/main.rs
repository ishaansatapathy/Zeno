use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{bail, Context};
use tracing_subscriber::EnvFilter;
use zeno_api::auth::counters::RedisCounters;
use zeno_api::auth::password::{PasswordParams, Passwords};
use zeno_api::config::ApiConfig;
use zeno_api::mail::LogMailer;
use zeno_api::state::AppState;
use zeno_core::storage::S3Store;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    let logs = tracing_subscriber::fmt().with_env_filter(
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn")),
    );
    if std::env::var("LOG_FORMAT").is_ok_and(|v| v.eq_ignore_ascii_case("json")) {
        logs.json().init();
    } else {
        logs.init();
    }

    // `api --healthcheck`: what the container's health check runs (the image has no shell or curl).
    if std::env::args().nth(1).as_deref() == Some("--healthcheck") {
        let addr = zeno_core::config::parse_or("BIND_ADDR", "0.0.0.0:8080".parse()?)?;
        std::process::exit(i32::from(!zeno_core::probe::http_ok(addr, "/health").await));
    }

    // Applies the schema and exits. Production runs it once per release, as a role that may change the
    // schema, before the API (which runs as a role that may only read and write rows) is started.
    // It needs only the database address, not the rest of the API's settings.
    if std::env::args().nth(1).as_deref() == Some("--migrate") {
        let url = zeno_core::config::required("DATABASE_URL")?;
        let db = zeno_core::db::connect(&url, 2)
            .await
            .context("could not connect to Postgres")?;
        zeno_core::db::MIGRATOR
            .run(&db)
            .await
            .context("running migrations")?;
        tracing::info!("migrations are up to date");
        return Ok(());
    }

    // Runs the nightly ledger checks once and exits non-zero if the book disagrees with the rest: what a restore drill
    // runs against a restored copy. Needs only the database address.
    if std::env::args().nth(1).as_deref() == Some("--check-integrity") {
        let url = zeno_core::config::required("DATABASE_URL")?;
        let db = zeno_core::db::connect(&url, 2)
            .await
            .context("could not connect to Postgres")?;
        let found = zeno_api::ledger::integrity::check(&db)
            .await
            .context("running the integrity checks")?;
        for problem in &found {
            tracing::error!(
                kind = problem.kind,
                subject = %problem.subject,
                detail = %problem.detail,
                "integrity problem"
            );
        }
        if !found.is_empty() {
            bail!("{} integrity problems", found.len());
        }
        tracing::info!("ledger integrity: clean");
        return Ok(());
    }

    let config = ApiConfig::from_env().context("invalid configuration")?;
    if std::env::args().nth(1).as_deref() == Some("--rebuild-analytics") {
        let db = zeno_core::db::connect(&config.core.database_url, 2).await?;
        if !zeno_api::analytics::refresh::rebuild(&db).await? {
            bail!("an analytics refresh is already running");
        }
        tracing::info!("rebuilt analytics for the retained history");
        return Ok(());
    }
    if config.core.env.is_production() {
        bail!("production requires a mail transport and mandatory second-factor authentication for staff");
    }

    if config.payments.uses_test_keys() && config.core.env.is_production() {
        tracing::warn!("production is configured with Razorpay test keys: no real money will move");
    }

    // Each request that touches the database holds one connection for as long as its queries take, so this number is
    // the ceiling on concurrent queries, and with it on requests per second (deploy/loadtest/README.md). The
    // database's own limit (`max_connections`, 100 by default) is shared by every service that connects to it.
    let pool_size: u32 = zeno_core::config::parse_or("DB_MAX_CONNECTIONS", 10u32)
        .context("invalid configuration")?;
    if !(1..=500).contains(&pool_size) {
        bail!("DB_MAX_CONNECTIONS must be between 1 and 500, not {pool_size}");
    }
    let db = zeno_core::db::connect(&config.core.database_url, pool_size)
        .await
        .context("could not connect to Postgres")?;
    // Development applies the schema as it starts. A deployment that applies it as a separate step, as a role
    // the API does not log in as (deploy/compose.prod.yml), turns this off.
    if !config.core.env.is_production()
        && zeno_core::config::parse_or("MIGRATE_ON_START", true).context("invalid configuration")?
    {
        zeno_core::db::MIGRATOR
            .run(&db)
            .await
            .context("running migrations")?;
    }
    zeno_api::analytics::refresh::maintain_sample_partitions(&db)
        .await
        .context("preparing analytics sample partitions")?;

    let redis = redis::Client::open(config.core.redis_url.as_str()).context("invalid REDIS_URL")?;
    let redis = redis::aio::ConnectionManager::new(redis)
        .await
        .context("could not connect to Redis")?;

    let store = S3Store::new(&config.storage).context("invalid storage configuration")?;
    if !config.core.env.is_production() {
        store
            .ensure_bucket()
            .await
            .context("could not reach object storage")?;
    }

    let bind_addr = config.core.bind_addr;
    // Metrics are served only where the operator says (METRICS_ADDR, an internal address); unset means off.
    let metrics_addr = zeno_core::metrics::addr_from_env().map_err(|err| anyhow::anyhow!(err))?;
    if let Some(bound) = zeno_core::metrics::start("api", metrics_addr)
        .await
        .context("could not start the metrics endpoint")?
    {
        tracing::info!("metrics on {bound}");
    }
    let state = AppState::new(
        db,
        config,
        Arc::new(RedisCounters::new(redis.clone())),
        Arc::new(LogMailer),
        Passwords::new(PasswordParams::default())?,
        store,
    )
    .with_limiter(zeno_core::ratelimit::RateLimiter::redis(redis.clone()))
    .with_views(zeno_core::views::ViewCounter::redis(redis));

    tracing::info!(provider = state.payments.name(), "payments ready");
    zeno_api::observability::spawn_sampler(state.db.clone());
    zeno_api::auth::cleanup::spawn_periodic(state.clone());

    zeno_api::outbox::spawn_retry_loop(state.clone());
    zeno_api::privacy::exports::spawn_periodic(state.clone());
    zeno_api::privacy::erasure::spawn_periodic(state.clone());
    zeno_api::ledger::integrity::spawn_daily(state.clone());
    zeno_api::analytics::refresh::spawn_periodic(state.db.clone());
    zeno_api::usage::rollup::spawn_periodic(state.db.clone());
    zeno_api::billing::dunning::spawn_periodic(state.clone());
    zeno_api::reconcile::spawn_periodic(
        state.clone(),
        std::time::Duration::from_secs(state.config.reconcile_interval_secs),
    );
    zeno_api::views::flush::spawn_periodic(
        state.clone(),
        std::time::Duration::from_secs(state.config.view_flush_interval_secs),
    );
    let background = state.background.clone();
    let shutdown_state = state.clone();
    let listener = tokio::net::TcpListener::bind(bind_addr).await?;
    tracing::info!("api listening on {bind_addr}");
    axum::serve(
        listener,
        zeno_api::build_app(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        zeno_core::shutdown::signal().await;
        tracing::info!("shutting down");
    })
    .await?;

    // Let queued emails and follow-up jobs finish, but never hang shutdown on them.
    let _ = tokio::time::timeout(std::time::Duration::from_secs(10), background.idle()).await;
    // Counts still in Redis are not lost (another instance will flush them), but writing them
    // now keeps the owner's numbers from waiting on the next instance's timer.
    let _ = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        zeno_api::views::flush::run_once(&shutdown_state),
    )
    .await;
    Ok(())
}
