use std::sync::Arc;

use url::Url;

use crate::auth::tokens::TokenKeys;
use crate::invoices::InvoicesConfig;
use crate::ledger::LedgerConfig;
use crate::payments::PaymentsConfig;
use zeno_core::config::{keyring_from_env, parse_or, required, Config, ConfigError};
use zeno_core::playback::PlaybackSigner;
use zeno_core::storage::StorageConfig;

pub struct ApiConfig {
    pub core: Config,
    /// Origin (scheme + host + port) of the web app, without a trailing slash.
    pub client_origin: String,
    /// Browser extensions allowed to call the API as the person using them, each as
    /// `chrome-extension://<id>`. Empty by default: nothing but the web app is.
    pub extension_origins: Vec<String>,
    pub jwt_access_keys: Arc<TokenKeys>,
    pub share_view_secret: String,
    pub cookie_secure: bool,
    pub trusted_proxy_hops: usize,
    pub storage: StorageConfig,
    /// Largest video a creator may upload, in bytes.
    pub max_upload_bytes: u64,
    /// What an account may keep unless it has a limit of its own (`users.storage_quota_bytes`).
    pub default_storage_quota_bytes: u64,
    /// Days the original upload is kept once a video is ready (or has failed), in case it needs
    /// re-encoding. After that only the encrypted renditions remain.
    pub source_retention_days: u32,
    /// Signs playback tokens; the key server holds the same secret to check them.
    pub playback: PlaybackSigner,
    /// Public base URL of the key server, without a trailing slash. Key URIs in served
    /// playlists point here.
    pub key_server_url: String,
    /// Playback sessions one account may have open at once.
    pub max_concurrent_streams: u32,
    /// Accounts one network may create in an hour (`REGISTER_LIMIT_PER_HOUR`, default 10). Only a test environment that
    /// signs up many accounts from one address has a reason to raise it.
    pub register_limit_per_hour: u32,
    /// Where course and avatar images are served from, without a trailing slash: a CDN in front
    /// of the bucket. Unset, images are served through short-lived presigned links instead.
    pub image_base_url: Option<String>,
    /// Which payment provider runs; production refuses the fake one.
    pub payments: PaymentsConfig,
    /// Minutes a checkout stays payable before its order expires.
    pub order_ttl_minutes: u32,
    /// Seconds between passes of the payment reconciliation job.
    pub reconcile_interval_secs: u64,
    /// Seconds between moves of view counts from Redis to Postgres. Views reach the owner's
    /// numbers up to this late.
    pub view_flush_interval_secs: u64,
    /// Invoices: off until the tax side has been advised on.
    pub invoices: InvoicesConfig,
    /// The earnings ledger: the fallback gateway fee and the smallest payout.
    pub ledger: LedgerConfig,
}

impl ApiConfig {
    pub fn from_env() -> Result<Self, ConfigError> {
        let core = Config::from_env("0.0.0.0:8080")?;
        let client_origin = parse_client_origin(&required("CLIENT_URL")?)?;
        let extension_origins = match std::env::var("EXTENSION_ORIGINS") {
            Ok(raw) => parse_extension_origins(&raw)?,
            Err(_) => Vec::new(),
        };
        let jwt_ring = keyring_from_env("JWT_ACCESS_SECRETS", "JWT_ACCESS_SECRETS_FILE")?;
        let jwt_access_keys = Arc::new(TokenKeys::from_lookup(|name| {
            if name == "JWT_ACCESS_SECRETS" {
                jwt_ring.clone()
            } else {
                std::env::var(name).ok()
            }
        })?);
        let share_view_secret = std::env::var("SHARE_VIEW_SECRET")
            .ok()
            .filter(|secret| !secret.trim().is_empty())
            .or_else(|| std::env::var("JWT_ACCESS_SECRET").ok())
            .ok_or(ConfigError::Missing("SHARE_VIEW_SECRET"))?;
        let cookie_secure = parse_or("COOKIE_SECURE", false)?;
        let trusted_proxy_hops = parse_or("TRUSTED_PROXY_HOPS", 0usize)?;
        let storage = StorageConfig::from_env()?;
        let max_upload_bytes = parse_or("MAX_UPLOAD_BYTES", 10u64 * 1024 * 1024 * 1024)?;
        let default_storage_quota_bytes =
            parse_or("DEFAULT_STORAGE_QUOTA_BYTES", 25u64 * 1024 * 1024 * 1024)?;
        if i64::try_from(default_storage_quota_bytes).is_err() {
            return Err(ConfigError::Invalid {
                name: "DEFAULT_STORAGE_QUOTA_BYTES",
                reason: "is more than a database number can hold".into(),
            });
        }
        let source_retention_days = parse_or("SOURCE_RETENTION_DAYS", 7u32)?;
        let playback = PlaybackSigner::from_env()?;
        let key_server_url = parse_public_url("KEY_SERVER_URL", &required("KEY_SERVER_URL")?)?;
        let max_concurrent_streams = parse_or("MAX_CONCURRENT_STREAMS", 2u32)?;
        let register_limit_per_hour = parse_or("REGISTER_LIMIT_PER_HOUR", 10u32)?;
        let image_base_url = match std::env::var("IMAGE_BASE_URL") {
            Ok(raw) if !raw.trim().is_empty() => Some(parse_public_url("IMAGE_BASE_URL", &raw)?),
            _ => None,
        };
        let payments = PaymentsConfig::from_env(core.env.is_production())?;
        let order_ttl_minutes = parse_or("ORDER_TTL_MINUTES", 30u32)?;
        if !(5..=1440).contains(&order_ttl_minutes) {
            return Err(ConfigError::Invalid {
                name: "ORDER_TTL_MINUTES",
                reason: "must be between 5 and 1440".into(),
            });
        }
        let invoices = InvoicesConfig::from_env()?;
        let ledger = LedgerConfig::from_env()?;
        let reconcile_interval_secs = parse_or("RECONCILE_INTERVAL_SECS", 300u64)?;
        if !(30..=3600).contains(&reconcile_interval_secs) {
            return Err(ConfigError::Invalid {
                name: "RECONCILE_INTERVAL_SECS",
                reason: "must be between 30 and 3600".into(),
            });
        }
        let view_flush_interval_secs = parse_or("VIEW_FLUSH_INTERVAL_SECS", 60u64)?;
        if !(5..=3600).contains(&view_flush_interval_secs) {
            return Err(ConfigError::Invalid {
                name: "VIEW_FLUSH_INTERVAL_SECS",
                reason: "must be between 5 and 3600".into(),
            });
        }
        if register_limit_per_hour == 0 {
            return Err(ConfigError::Invalid {
                name: "REGISTER_LIMIT_PER_HOUR",
                reason: "must be at least 1".into(),
            });
        }
        if max_concurrent_streams == 0 {
            return Err(ConfigError::Invalid {
                name: "MAX_CONCURRENT_STREAMS",
                reason: "must be at least 1".into(),
            });
        }

        if share_view_secret.len() < 32 {
            return Err(ConfigError::Invalid {
                name: "SHARE_VIEW_SECRET",
                reason: "must be at least 32 bytes".into(),
            });
        }
        if core.env.is_production() {
            if !cookie_secure {
                return Err(ConfigError::Invalid {
                    name: "COOKIE_SECURE",
                    reason: "must be true in production".into(),
                });
            }
            if !key_server_url.starts_with("https://") {
                return Err(ConfigError::Invalid {
                    name: "KEY_SERVER_URL",
                    reason: "must use https in production".into(),
                });
            }
            if image_base_url
                .as_deref()
                .is_some_and(|url| !url.starts_with("https://"))
            {
                return Err(ConfigError::Invalid {
                    name: "IMAGE_BASE_URL",
                    reason: "must use https in production".into(),
                });
            }
            if !client_origin.starts_with("https://") {
                return Err(ConfigError::Invalid {
                    name: "CLIENT_URL",
                    reason: "must use https in production".into(),
                });
            }
        }

        Ok(Self {
            core,
            client_origin,
            extension_origins,
            jwt_access_keys,
            share_view_secret,
            cookie_secure,
            trusted_proxy_hops,
            storage,
            max_upload_bytes,
            default_storage_quota_bytes,
            source_retention_days,
            playback,
            key_server_url,
            max_concurrent_streams,
            register_limit_per_hour,
            image_base_url,
            payments,
            order_ttl_minutes,
            reconcile_interval_secs,
            view_flush_interval_secs,
            invoices,
            ledger,
        })
    }
}

/// An http(s) URL with no query or fragment, returned without a trailing slash.
pub fn parse_public_url(name: &'static str, raw: &str) -> Result<String, ConfigError> {
    let invalid = |reason: &str| ConfigError::Invalid {
        name,
        reason: reason.to_string(),
    };
    let url = Url::parse(raw.trim()).map_err(|e| invalid(&e.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(invalid("scheme must be http or https"));
    }
    if url.query().is_some() || url.fragment().is_some() || !url.username().is_empty() {
        return Err(invalid("must not carry a query, fragment or credentials"));
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// A comma-separated list of `chrome-extension://<id>`, where an id is 32 letters from a to p. Anything
/// else is refused rather than skipped: a typo here would silently lock an extension out.
pub fn parse_extension_origins(raw: &str) -> Result<Vec<String>, ConfigError> {
    let mut origins = Vec::new();
    for item in raw
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
    {
        let id = item.strip_prefix("chrome-extension://");
        let valid =
            id.is_some_and(|id| id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b)));
        if !valid {
            return Err(ConfigError::Invalid {
                name: "EXTENSION_ORIGINS",
                reason: format!(
                    "`{item}` is not chrome-extension:// followed by a 32-letter extension id"
                ),
            });
        }
        if !origins.iter().any(|known| known == item) {
            origins.push(item.to_owned());
        }
    }
    Ok(origins)
}

pub fn parse_client_origin(raw: &str) -> Result<String, ConfigError> {
    let invalid = |reason: &str| ConfigError::Invalid {
        name: "CLIENT_URL",
        reason: reason.to_string(),
    };
    let url = Url::parse(raw.trim()).map_err(|e| invalid(&e.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(invalid("scheme must be http or https"));
    }
    let origin = url.origin();
    if !origin.is_tuple() {
        return Err(invalid("must include a host"));
    }
    Ok(origin.ascii_serialization())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_drops_path_and_trailing_slash() {
        assert_eq!(
            parse_client_origin("http://localhost:3000/").unwrap(),
            "http://localhost:3000"
        );
        assert_eq!(
            parse_client_origin("https://zeno.in/app/login?x=1").unwrap(),
            "https://zeno.in"
        );
    }

    const ID: &str = "abcdefghijklmnopabcdefghijklmnop";

    #[test]
    fn extension_origins_are_a_list_of_exact_ids() {
        assert_eq!(parse_extension_origins("").unwrap(), Vec::<String>::new());
        let one = format!("chrome-extension://{ID}");
        assert_eq!(
            parse_extension_origins(&format!(" {one} , {one},")).unwrap(),
            vec![one.clone()]
        );
        for bad in [
            "chrome-extension://short",
            &format!("chrome-extension://{ID}/"),
            &format!("chrome-extension://{}", ID.to_uppercase()),
            &format!("chrome-extension://{}z", &ID[..31]),
            &format!("https://{ID}"),
            ID,
        ] {
            assert!(parse_extension_origins(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn origin_rejects_non_http_and_garbage() {
        assert!(parse_client_origin("ftp://zeno.in").is_err());
        assert!(parse_client_origin("not a url").is_err());
        assert!(parse_client_origin("javascript:alert(1)").is_err());
    }
}
