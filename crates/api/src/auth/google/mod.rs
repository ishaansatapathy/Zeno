//! Signing in with Google: OpenID Connect's authorization code flow, with PKCE and a nonce.
//!
//! The browser goes to Google from `GET /v1/auth/google/start` and comes back to `GET /v1/auth/google/callback`
//! with a one-time code. The API trades the code for an ID token directly with Google's token endpoint, over TLS,
//! which is what lets it trust the token without checking its signature (OpenID Connect Core 3.1.3.7, rule 6); every
//! claim that says whom the token is for, and that it answers this attempt, is still checked ([`claims`]).
//!
//! Who the person is goes by Google's id for them (`sub`), never by the address alone. An address is only used to
//! find an existing account when Google vouches for the mailbox (`email_verified`, and Gmail or a Google Workspace
//! domain); otherwise the person signs in with their password and connects Google from Settings.

pub mod claims;
pub mod client;
pub mod dto;
pub mod repo;
pub mod routes;
pub mod service;

use std::sync::Arc;

pub use client::{
    Exchange, FakeGoogle, GoogleConfig, GoogleTokens, HttpGoogle, TokenError, DEFAULT_AUTH_URL,
};

/// Google sign-in as the running API uses it: switched on only when a client ID and secret are configured.
#[derive(Clone)]
pub struct Google {
    pub client_id: String,
    pub auth_url: String,
    /// Where Google sends the browser back: the web app's own origin, which passes `/v1` on to the API.
    pub redirect_uri: String,
    pub tokens: Arc<dyn GoogleTokens>,
}

impl Google {
    pub fn new(client_origin: &str, config: &GoogleConfig, tokens: Arc<dyn GoogleTokens>) -> Self {
        Self {
            client_id: config.client_id.clone(),
            auth_url: config.auth_url.clone(),
            redirect_uri: redirect_uri(client_origin),
            tokens,
        }
    }
}

/// The address to register in Google Cloud as an authorised redirect URI.
pub fn redirect_uri(client_origin: &str) -> String {
    format!("{client_origin}/v1/auth/google/callback")
}
