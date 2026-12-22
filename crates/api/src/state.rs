use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use sqlx::PgPool;
use tokio::sync::Notify;
use zeno_core::delivery::SegmentSigner;
use zeno_core::payments::PaymentProvider;
use zeno_core::ratelimit::RateLimiter;
use zeno_core::storage::S3Store;
use zeno_core::views::ViewCounter;

use crate::auth::counters::CounterStore;
use crate::auth::google::{Google, GoogleTokens, HttpGoogle};
use crate::auth::password::Passwords;
use crate::auth::tokens::TokenKeys;
use crate::config::ApiConfig;
use crate::mail::Mailer;

/// Fire-and-forget tasks that can still be waited for: shutdown drains them so queued
/// emails aren't dropped, and tests settle on them instead of sleeping.
#[derive(Clone, Default)]
pub struct Background {
    inflight: Arc<AtomicUsize>,
    idle: Arc<Notify>,
}

struct InflightGuard(Background);

impl Drop for InflightGuard {
    fn drop(&mut self) {
        if self.0.inflight.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.0.idle.notify_waiters();
        }
    }
}

impl Background {
    pub fn spawn<F>(&self, task: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        self.inflight.fetch_add(1, Ordering::SeqCst);
        let guard = InflightGuard(self.clone());
        tokio::spawn(async move {
            let _guard = guard;
            task.await;
        });
    }

    pub async fn idle(&self) {
        loop {
            let notified = self.idle.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.inflight.load(Ordering::SeqCst) == 0 {
                return;
            }
            notified.await;
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub db: PgPool,
    pub config: Arc<ApiConfig>,
    pub counters: Arc<dyn CounterStore>,
    pub mailer: Arc<dyn Mailer>,
    pub passwords: Passwords,
    pub tokens: Arc<TokenKeys>,
    pub background: Background,
    pub store: S3Store,
    /// Turns a segment's object key into the address a player fetches it from: the CDN when one is configured, the
    /// private bucket (presigned) otherwise.
    pub segments: Arc<dyn SegmentSigner>,
    pub limiter: RateLimiter,
    /// Where views are counted before a flush writes them to Postgres.
    pub views: ViewCounter,
    pub payments: Arc<dyn PaymentProvider>,
    /// Signing in with Google; `None` when it is not configured.
    pub google: Option<Google>,
}

impl AppState {
    pub fn new(
        db: PgPool,
        config: ApiConfig,
        counters: Arc<dyn CounterStore>,
        mailer: Arc<dyn Mailer>,
        passwords: Passwords,
        store: S3Store,
    ) -> Self {
        let tokens = config.jwt_access_keys.clone();
        let segments: Arc<dyn SegmentSigner> = match &config.cdn {
            Some(cdn) => Arc::new(cdn.clone()),
            None => Arc::new(store.clone()),
        };
        // The provider comes from configuration, which already refused "fake" in production.
        let payments = config
            .payments
            .build()
            .expect("the payment provider could not be built from its configuration");
        let google = config.google.as_ref().map(|google| {
            let tokens: Arc<dyn GoogleTokens> = Arc::new(
                HttpGoogle::new(google).expect("the Google client could not be built"),
            );
            Google::new(&config.client_origin, google, tokens)
        });
        Self {
            db,
            config: Arc::new(config),
            counters,
            mailer,
            passwords,
            tokens,
            background: Background::default(),
            store,
            segments,
            limiter: RateLimiter::memory(),
            views: ViewCounter::memory(),
            payments,
            google,
        }
    }

    /// Replaces the provider built from configuration, to hold on to a handle on it in tests.
    pub fn with_payments(mut self, payments: Arc<dyn PaymentProvider>) -> Self {
        self.payments = payments;
        self
    }

    /// Switches Google sign-in on with `tokens` standing in for Google's token endpoint, as tests do.
    pub fn with_google(mut self, client_id: &str, tokens: Arc<dyn GoogleTokens>) -> Self {
        self.google = Some(Google {
            client_id: client_id.to_owned(),
            auth_url: crate::auth::google::DEFAULT_AUTH_URL.to_owned(),
            redirect_uri: crate::auth::google::redirect_uri(&self.config.client_origin),
            tokens,
        });
        self
    }

    /// Replaces the per-process request counters with shared ones (Redis) or, in tests, a
    /// limiter with a controllable clock.
    pub fn with_limiter(mut self, limiter: RateLimiter) -> Self {
        self.limiter = limiter;
        self
    }

    /// Replaces the per-process view counter with the shared one (Redis) or, in tests, one with
    /// a controllable clock.
    pub fn with_views(mut self, views: ViewCounter) -> Self {
        self.views = views;
        self
    }
}
