use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use zeno_core::config::ConfigError;

use crate::secret::Secret;

pub const DEFAULT_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const DEFAULT_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const CLIENT_ID_SUFFIX: &str = ".apps.googleusercontent.com";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// A token answer is a few kilobytes; anything far larger is not Google's.
const MAX_RESPONSE_BYTES: usize = 64 * 1024;

/// The OAuth client made for Zeno in Google Cloud (APIs & Services, Credentials: a "Web application" client).
#[derive(Clone)]
pub struct GoogleConfig {
    pub client_id: String,
    pub client_secret: Secret,
    pub auth_url: String,
    pub token_url: String,
}

impl std::fmt::Debug for GoogleConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoogleConfig")
            .field("client_id", &self.client_id)
            .field("auth_url", &self.auth_url)
            .field("token_url", &self.token_url)
            .finish_non_exhaustive()
    }
}

impl GoogleConfig {
    /// `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` (or `GOOGLE_CLIENT_SECRET_FILE`): both, or neither for no Google
    /// sign-in. Outside production `GOOGLE_AUTH_URL` and `GOOGLE_TOKEN_URL` can point at a stand-in for Google.
    pub fn from_env(production: bool) -> Result<Option<Self>, ConfigError> {
        Self::from_lookup(zeno_core::config::checked_var, production)
    }

    /// `from_env` with the environment passed in, so every rule can be tested without touching the process.
    pub fn from_lookup(
        get: impl Fn(&'static str) -> Result<Option<String>, ConfigError>,
        production: bool,
    ) -> Result<Option<Self>, ConfigError> {
        let value = |name: &'static str| -> Result<Option<String>, ConfigError> {
            Ok(get(name)?
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty()))
        };
        let invalid = |name: &'static str, reason: &str| ConfigError::Invalid {
            name,
            reason: reason.to_owned(),
        };
        let (client_id, client_secret) =
            match (value("GOOGLE_CLIENT_ID")?, value("GOOGLE_CLIENT_SECRET")?) {
                (None, None) => return Ok(None),
                (Some(_), None) => return Err(ConfigError::Missing("GOOGLE_CLIENT_SECRET")),
                (None, Some(_)) => return Err(ConfigError::Missing("GOOGLE_CLIENT_ID")),
                (Some(id), Some(secret)) => (id, secret),
            };
        let id_chars = client_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        if !client_id.ends_with(CLIENT_ID_SUFFIX)
            || client_id.len() <= CLIENT_ID_SUFFIX.len()
            || client_id.len() > 200
            || !id_chars
        {
            return Err(invalid(
                "GOOGLE_CLIENT_ID",
                "must be the client ID Google Cloud shows, ending in .apps.googleusercontent.com",
            ));
        }
        if !(8..=256).contains(&client_secret.len())
            || client_secret
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(invalid(
                "GOOGLE_CLIENT_SECRET",
                "must be the client secret Google Cloud shows, without spaces",
            ));
        }
        let endpoint = |name: &'static str, default: &str| -> Result<String, ConfigError> {
            match value(name)? {
                None => Ok(default.to_owned()),
                // The ID token is trusted because it comes straight from Google over TLS; anywhere else, it would not be.
                Some(_) if production => Err(invalid(
                    name,
                    "can only be changed outside production: the sign-in trusts Google's own address",
                )),
                Some(raw) => crate::config::parse_public_url(name, &raw),
            }
        };
        Ok(Some(Self {
            client_id,
            client_secret: Secret::new(client_secret),
            auth_url: endpoint("GOOGLE_AUTH_URL", DEFAULT_AUTH_URL)?,
            token_url: endpoint("GOOGLE_TOKEN_URL", DEFAULT_TOKEN_URL)?,
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    /// Google turned the code down: already used, expired, or not made for this client (`invalid_grant` and kin).
    #[error("Google refused the code: {0}")]
    Refused(String),
    /// Google could not be reached, or answered with something that is not a token.
    #[error("Google is unavailable: {0}")]
    Unavailable(String),
}

/// The one call the API makes to Google.
#[async_trait]
pub trait GoogleTokens: Send + Sync {
    /// Trades the one-time code Google sent the browser back with for the ID token that says who signed in.
    async fn exchange(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<String, TokenError>;
}

/// Google's real token endpoint.
pub struct HttpGoogle {
    http: reqwest::Client,
    token_url: String,
    client_id: String,
    client_secret: Secret,
}

impl HttpGoogle {
    pub fn new(config: &GoogleConfig) -> Result<Self, TokenError> {
        // reqwest is built without a bundled TLS provider; installing ring is idempotent.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .redirect(reqwest::redirect::Policy::none())
            .user_agent("zeno-api")
            .build()
            .map_err(|e| TokenError::Unavailable(e.without_url().to_string()))?;
        Ok(Self {
            http,
            token_url: config.token_url.clone(),
            client_id: config.client_id.clone(),
            client_secret: config.client_secret.clone(),
        })
    }
}

#[async_trait]
impl GoogleTokens for HttpGoogle {
    async fn exchange(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<String, TokenError> {
        let body = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "authorization_code")
            .append_pair("code", code)
            .append_pair("code_verifier", verifier)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("client_id", &self.client_id)
            .append_pair("client_secret", self.client_secret.expose())
            .finish();
        let unavailable = |e: reqwest::Error| TokenError::Unavailable(e.without_url().to_string());
        let response = self
            .http
            .post(&self.token_url)
            .header("content-type", "application/x-www-form-urlencoded")
            .header("accept", "application/json")
            .body(body)
            .send()
            .await
            .map_err(unavailable)?;
        let status = response.status();
        if response
            .content_length()
            .is_some_and(|n| n > MAX_RESPONSE_BYTES as u64)
        {
            return Err(TokenError::Unavailable("the answer is too large".into()));
        }
        let bytes = response.bytes().await.map_err(unavailable)?;
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(TokenError::Unavailable("the answer is too large".into()));
        }
        let answer: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| TokenError::Unavailable(format!("status {status}, not JSON")))?;
        if status.is_success() {
            return answer["id_token"]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| TokenError::Unavailable("the answer has no ID token".into()));
        }
        if status.is_client_error() {
            let error: String = answer["error"]
                .as_str()
                .unwrap_or("unknown")
                .chars()
                .filter(|c| c.is_ascii_graphic())
                .take(64)
                .collect();
            return Err(TokenError::Refused(error));
        }
        Err(TokenError::Unavailable(format!("status {status}")))
    }
}

/// One question the API asked the stand-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exchange {
    pub code: String,
    pub verifier: String,
    pub redirect_uri: String,
}

/// Stands in for Google in tests: answers a code with whatever the test put there, and remembers what it was asked.
#[derive(Clone, Default)]
pub struct FakeGoogle {
    answers: Arc<Mutex<HashMap<String, Result<String, TokenError>>>>,
    asked: Arc<Mutex<Vec<Exchange>>>,
}

impl FakeGoogle {
    pub fn new() -> Self {
        Self::default()
    }

    /// `code` will be traded for `id_token`.
    pub fn answer(&self, code: &str, id_token: impl Into<String>) {
        self.lock_answers()
            .insert(code.to_owned(), Ok(id_token.into()));
    }

    /// `code` will be turned down, as Google does with `invalid_grant`.
    pub fn refuse(&self, code: &str) {
        self.lock_answers().insert(
            code.to_owned(),
            Err(TokenError::Refused("invalid_grant".into())),
        );
    }

    /// Google will not answer for `code`.
    pub fn fail(&self, code: &str) {
        self.lock_answers().insert(
            code.to_owned(),
            Err(TokenError::Unavailable("connection refused".into())),
        );
    }

    pub fn asked(&self) -> Vec<Exchange> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn lock_answers(
        &self,
    ) -> std::sync::MutexGuard<'_, HashMap<String, Result<String, TokenError>>> {
        self.answers.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[async_trait]
impl GoogleTokens for FakeGoogle {
    async fn exchange(
        &self,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<String, TokenError> {
        self.asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Exchange {
                code: code.to_owned(),
                verifier: verifier.to_owned(),
                redirect_uri: redirect_uri.to_owned(),
            });
        // A code is used once, as with Google.
        self.lock_answers()
            .remove(code)
            .unwrap_or_else(|| Err(TokenError::Refused("invalid_grant".into())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "1234567890-abcdefghijklmnop.apps.googleusercontent.com";
    const SECRET: &str = "GOCSPX-abcdefghijklmnopqrstuvwx";

    fn lookup<'a>(
        pairs: &'a [(&'static str, &'a str)],
    ) -> impl Fn(&'static str) -> Result<Option<String>, ConfigError> + 'a {
        move |name| {
            Ok(pairs
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_owned()))
        }
    }

    #[test]
    fn google_is_off_without_both_settings_and_an_error_with_only_one() {
        assert!(GoogleConfig::from_lookup(lookup(&[]), true)
            .unwrap()
            .is_none());
        assert!(
            GoogleConfig::from_lookup(lookup(&[("GOOGLE_CLIENT_ID", "  ")]), true)
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            GoogleConfig::from_lookup(lookup(&[("GOOGLE_CLIENT_ID", ID)]), false),
            Err(ConfigError::Missing("GOOGLE_CLIENT_SECRET"))
        ));
        assert!(matches!(
            GoogleConfig::from_lookup(lookup(&[("GOOGLE_CLIENT_SECRET", SECRET)]), false),
            Err(ConfigError::Missing("GOOGLE_CLIENT_ID"))
        ));
    }

    #[test]
    fn a_configured_client_talks_to_google_itself() {
        let config = GoogleConfig::from_lookup(
            lookup(&[
                ("GOOGLE_CLIENT_ID", &format!(" {ID} ")),
                ("GOOGLE_CLIENT_SECRET", SECRET),
            ]),
            true,
        )
        .unwrap()
        .unwrap();
        assert_eq!(config.client_id, ID);
        assert_eq!(config.client_secret.expose(), SECRET);
        assert_eq!(config.auth_url, DEFAULT_AUTH_URL);
        assert_eq!(config.token_url, DEFAULT_TOKEN_URL);
        assert!(
            !format!("{config:?}").contains(SECRET),
            "the secret stays out of logs"
        );
    }

    #[test]
    fn ids_and_secrets_that_cannot_be_googles_are_refused() {
        for bad in [
            "1234567890-abcdefghijklmnop",
            ".apps.googleusercontent.com",
            "my client.apps.googleusercontent.com",
            "1234<script>.apps.googleusercontent.com",
        ] {
            let result = GoogleConfig::from_lookup(
                lookup(&[("GOOGLE_CLIENT_ID", bad), ("GOOGLE_CLIENT_SECRET", SECRET)]),
                false,
            );
            assert!(
                matches!(
                    result,
                    Err(ConfigError::Invalid {
                        name: "GOOGLE_CLIENT_ID",
                        ..
                    })
                ),
                "{bad}"
            );
        }
        for bad in ["short", "GOCSPX-has a space in it"] {
            let result = GoogleConfig::from_lookup(
                lookup(&[("GOOGLE_CLIENT_ID", ID), ("GOOGLE_CLIENT_SECRET", bad)]),
                false,
            );
            assert!(
                matches!(
                    result,
                    Err(ConfigError::Invalid {
                        name: "GOOGLE_CLIENT_SECRET",
                        ..
                    })
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn a_stand_in_for_google_is_for_development_only() {
        let pairs = [
            ("GOOGLE_CLIENT_ID", ID),
            ("GOOGLE_CLIENT_SECRET", SECRET),
            ("GOOGLE_TOKEN_URL", "http://127.0.0.1:9999/token"),
        ];
        let local = GoogleConfig::from_lookup(lookup(&pairs), false)
            .unwrap()
            .unwrap();
        assert_eq!(local.token_url, "http://127.0.0.1:9999/token");
        assert!(matches!(
            GoogleConfig::from_lookup(lookup(&pairs), true),
            Err(ConfigError::Invalid {
                name: "GOOGLE_TOKEN_URL",
                ..
            })
        ));
        let junk = [
            ("GOOGLE_CLIENT_ID", ID),
            ("GOOGLE_CLIENT_SECRET", SECRET),
            ("GOOGLE_AUTH_URL", "ftp://example.com"),
        ];
        assert!(GoogleConfig::from_lookup(lookup(&junk), false).is_err());
    }
}
