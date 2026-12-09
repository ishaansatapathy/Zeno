//! Playback tokens: what a player carries to fetch playlists from the API and the content key
//! from the key server.
//!
//! A token names one playback session, the video and user it belongs to, and when it expires,
//! signed with HMAC-SHA256 under `PLAYBACK_TOKEN_SECRET` (shared by the API and the key server).
//! The token alone is never enough: both services also check that the session it names is still
//! open, so ending a session takes effect at once rather than when the token expires.
//!
//! Rotatable format: `v2.<key-id>.` + base64url(payload) + `.` + base64url(tag). The payload is
//! the fixed 56 bytes `session_id || video_id || user_id || expires_at (unix seconds, big endian)`.
//! Legacy `v1` tokens remain verifiable during migration. A fixed binary layout leaves nothing
//! to parse ambiguously.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, TimeZone, Utc};
use ring::hmac;
use uuid::Uuid;

use crate::config::{keyring_from_env, required, ConfigError};

const LEGACY_PREFIX: &str = "v1.";
const PREFIX: &str = "v2.";
const PAYLOAD_LEN: usize = 16 * 3 + 8;
const TAG_LEN: usize = 32;
/// Domain separation: a tag made for anything else under the same secret never verifies here.
const LEGACY_CONTEXT: &[u8] = b"zeno-playback-token-v1";
const CONTEXT: &[u8] = b"zeno-playback-token-v2";
/// Longest token accepted before any decoding is attempted.
const MAX_TOKEN_LEN: usize = 180;

/// The `user_id` in the token of someone watching through a share link: no account. It is the
/// nil UUID, which no real user can have (accounts get random v4 ids), so it cannot be mistaken
/// for one. The session row the token names says which link the viewing belongs to.
pub const ANONYMOUS_VIEWER: Uuid = Uuid::nil();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackClaims {
    pub session_id: Uuid,
    pub video_id: Uuid,
    pub user_id: Uuid,
    pub expires_at: DateTime<Utc>,
}

impl PlaybackClaims {
    /// The account behind this token, or `None` for a share-link viewer.
    pub fn account(&self) -> Option<Uuid> {
        (self.user_id != ANONYMOUS_VIEWER).then_some(self.user_id)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TokenError {
    #[error("malformed playback token")]
    Malformed,
    #[error("playback token signature is invalid")]
    BadSignature,
    #[error("playback token has expired")]
    Expired,
}

#[derive(Clone)]
pub struct PlaybackSigner {
    active: Option<u8>,
    keys: Arc<BTreeMap<u8, hmac::Key>>,
}

impl fmt::Debug for PlaybackSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PlaybackSigner(..)")
    }
}

impl PlaybackSigner {
    pub fn from_env() -> Result<Self, ConfigError> {
        match keyring_from_env("PLAYBACK_TOKEN_SECRETS", "PLAYBACK_TOKEN_SECRETS_FILE")? {
            Some(raw) => {
                let active = required("PLAYBACK_TOKEN_ACTIVE")?
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| ConfigError::Invalid {
                        name: "PLAYBACK_TOKEN_ACTIVE",
                        reason: "must be a key id from PLAYBACK_TOKEN_SECRETS".into(),
                    })?;
                Self::from_keyring(&raw, active)
            }
            None => Self::new(&required("PLAYBACK_TOKEN_SECRET")?),
        }
    }

    /// `secret` must be at least 32 bytes (`openssl rand -base64 48`).
    pub fn new(secret: &str) -> Result<Self, ConfigError> {
        let key = parse_key("PLAYBACK_TOKEN_SECRET", secret)?;
        let mut keys = BTreeMap::new();
        keys.insert(0, key);
        Ok(Self {
            active: None,
            keys: Arc::new(keys),
        })
    }

    /// Parses `id:secret,id:secret`. New tokens carry `active`; every listed key remains a
    /// verifier so rolling deploys and already-open sessions survive rotation.
    pub fn from_keyring(raw: &str, active: u8) -> Result<Self, ConfigError> {
        let invalid = |reason: &str| ConfigError::Invalid {
            name: "PLAYBACK_TOKEN_SECRETS",
            reason: reason.into(),
        };
        let mut keys = BTreeMap::new();
        for entry in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (id, secret) = entry
                .split_once(':')
                .ok_or_else(|| invalid("expected comma-separated id:secret entries"))?;
            let id = id
                .parse::<u8>()
                .map_err(|_| invalid("key ids must be integers from 0 to 255"))?;
            if keys
                .insert(id, parse_key("PLAYBACK_TOKEN_SECRETS", secret)?)
                .is_some()
            {
                return Err(invalid("key ids must be unique"));
            }
        }
        if keys.is_empty() {
            return Err(invalid("must contain at least one key"));
        }
        if !keys.contains_key(&active) {
            return Err(ConfigError::Invalid {
                name: "PLAYBACK_TOKEN_ACTIVE",
                reason: "does not name a key in PLAYBACK_TOKEN_SECRETS".into(),
            });
        }
        Ok(Self {
            active: Some(active),
            keys: Arc::new(keys),
        })
    }

    fn tag(key: &hmac::Key, context: &[u8], payload: &[u8]) -> hmac::Tag {
        let mut ctx = hmac::Context::with_key(key);
        ctx.update(context);
        ctx.update(payload);
        ctx.sign()
    }

    pub fn sign(&self, claims: &PlaybackClaims) -> String {
        let payload = encode(claims);
        match self.active {
            Some(id) => {
                let key = &self.keys[&id];
                let mut signed = Vec::with_capacity(1 + payload.len());
                signed.push(id);
                signed.extend_from_slice(&payload);
                let tag = Self::tag(key, CONTEXT, &signed);
                format!(
                    "{PREFIX}{id}.{}.{}",
                    URL_SAFE_NO_PAD.encode(payload),
                    URL_SAFE_NO_PAD.encode(tag.as_ref())
                )
            }
            None => {
                let tag = Self::tag(&self.keys[&0], LEGACY_CONTEXT, &payload);
                format!(
                    "{LEGACY_PREFIX}{}.{}",
                    URL_SAFE_NO_PAD.encode(payload),
                    URL_SAFE_NO_PAD.encode(tag.as_ref())
                )
            }
        }
    }

    /// Checks the signature first and only then looks at what the token claims.
    pub fn verify(&self, token: &str, now: DateTime<Utc>) -> Result<PlaybackClaims, TokenError> {
        if token.len() > MAX_TOKEN_LEN {
            return Err(TokenError::Malformed);
        }
        let (key, context, payload, tag, key_id) = if let Some(rest) = token.strip_prefix(PREFIX) {
            let mut parts = rest.split('.');
            // `u8::parse` also takes "+2" and "02"; only the canonical spelling is a token (see the test below).
            let id = parts
                .next()
                .filter(|s| {
                    !s.is_empty()
                        && s.bytes().all(|b| b.is_ascii_digit())
                        && (*s == "0" || !s.starts_with('0'))
                })
                .and_then(|s| s.parse::<u8>().ok())
                .ok_or(TokenError::Malformed)?;
            let payload = parts.next().ok_or(TokenError::Malformed)?;
            let tag = parts.next().ok_or(TokenError::Malformed)?;
            if parts.next().is_some() {
                return Err(TokenError::Malformed);
            }
            let key = self.keys.get(&id).ok_or(TokenError::BadSignature)?;
            (key, CONTEXT, payload, tag, Some(id))
        } else if let Some(rest) = token.strip_prefix(LEGACY_PREFIX) {
            let (payload, tag) = rest.split_once('.').ok_or(TokenError::Malformed)?;
            // Legacy tokens did not carry an id. During a rotation, try every retained key.
            let payload_bytes = URL_SAFE_NO_PAD
                .decode(payload)
                .map_err(|_| TokenError::Malformed)?;
            let tag_bytes = URL_SAFE_NO_PAD
                .decode(tag)
                .map_err(|_| TokenError::Malformed)?;
            if payload_bytes.len() != PAYLOAD_LEN || tag_bytes.len() != TAG_LEN {
                return Err(TokenError::Malformed);
            }
            let verified = self.keys.values().any(|key| {
                let mut message = Vec::with_capacity(LEGACY_CONTEXT.len() + payload_bytes.len());
                message.extend_from_slice(LEGACY_CONTEXT);
                message.extend_from_slice(&payload_bytes);
                hmac::verify(key, &message, &tag_bytes).is_ok()
            });
            if !verified {
                return Err(TokenError::BadSignature);
            }
            let claims = decode(&payload_bytes).ok_or(TokenError::Malformed)?;
            if claims.expires_at <= now {
                return Err(TokenError::Expired);
            }
            return Ok(claims);
        } else {
            return Err(TokenError::Malformed);
        };
        let payload = URL_SAFE_NO_PAD
            .decode(payload)
            .map_err(|_| TokenError::Malformed)?;
        let tag = URL_SAFE_NO_PAD
            .decode(tag)
            .map_err(|_| TokenError::Malformed)?;
        if payload.len() != PAYLOAD_LEN || tag.len() != TAG_LEN {
            return Err(TokenError::Malformed);
        }
        let mut message = Vec::with_capacity(context.len() + payload.len() + 1);
        message.extend_from_slice(context);
        if let Some(id) = key_id {
            message.push(id);
        }
        message.extend_from_slice(&payload);
        hmac::verify(key, &message, &tag).map_err(|_| TokenError::BadSignature)?;

        let claims = decode(&payload).ok_or(TokenError::Malformed)?;
        if claims.expires_at <= now {
            return Err(TokenError::Expired);
        }
        Ok(claims)
    }
}

fn parse_key(name: &'static str, secret: &str) -> Result<hmac::Key, ConfigError> {
    if secret.len() < 32 {
        return Err(ConfigError::Invalid {
            name,
            reason: "every secret must be at least 32 bytes".into(),
        });
    }
    Ok(hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()))
}

fn encode(claims: &PlaybackClaims) -> Vec<u8> {
    let mut out = Vec::with_capacity(PAYLOAD_LEN);
    out.extend_from_slice(claims.session_id.as_bytes());
    out.extend_from_slice(claims.video_id.as_bytes());
    out.extend_from_slice(claims.user_id.as_bytes());
    out.extend_from_slice(&claims.expires_at.timestamp().to_be_bytes());
    out
}

fn decode(payload: &[u8]) -> Option<PlaybackClaims> {
    let uuid = |range: std::ops::Range<usize>| Uuid::from_slice(&payload[range]).ok();
    let seconds = i64::from_be_bytes(payload[48..56].try_into().ok()?);
    Some(PlaybackClaims {
        session_id: uuid(0..16)?,
        video_id: uuid(16..32)?,
        user_id: uuid(32..48)?,
        expires_at: Utc.timestamp_opt(seconds, 0).single()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    const SECRET: &str = "a-test-secret-that-is-long-enough-to-use";

    fn signer() -> PlaybackSigner {
        PlaybackSigner::new(SECRET).unwrap()
    }

    fn claims(expires_in: Duration) -> PlaybackClaims {
        PlaybackClaims {
            session_id: Uuid::new_v4(),
            video_id: Uuid::new_v4(),
            user_id: Uuid::new_v4(),
            // Whole seconds: that is the precision the token carries.
            expires_at: Utc
                .timestamp_opt((Utc::now() + expires_in).timestamp(), 0)
                .unwrap(),
        }
    }

    #[test]
    fn a_signed_token_verifies_back_to_the_same_claims() {
        let c = claims(Duration::hours(1));
        let token = signer().sign(&c);
        assert!(token.starts_with("v1."));
        assert!(token.len() <= MAX_TOKEN_LEN);
        assert!(
            token
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "-_.".contains(ch)),
            "safe to put in a URL unescaped: {token}"
        );
        assert_eq!(signer().verify(&token, Utc::now()), Ok(c));
    }

    #[test]
    fn an_expired_token_is_refused_even_though_its_signature_is_good() {
        let c = claims(Duration::seconds(10));
        let token = signer().sign(&c);
        assert_eq!(
            signer().verify(&token, c.expires_at),
            Err(TokenError::Expired)
        );
        assert!(signer()
            .verify(&token, c.expires_at - Duration::seconds(1))
            .is_ok());
    }

    #[test]
    fn any_change_to_the_token_breaks_it() {
        let token = signer().sign(&claims(Duration::hours(1)));
        let bytes = token.as_bytes();
        for index in 0..bytes.len() {
            for replacement in *b"Ax-." {
                if bytes[index] == replacement {
                    continue;
                }
                let mut changed = bytes.to_vec();
                changed[index] = replacement;
                let changed = String::from_utf8(changed).unwrap();
                assert!(
                    signer().verify(&changed, Utc::now()).is_err(),
                    "{changed} still verified"
                );
            }
        }
    }

    #[test]
    fn swapping_in_another_payload_fails_the_signature() {
        let a = signer().sign(&claims(Duration::hours(1)));
        let b = signer().sign(&claims(Duration::hours(1)));
        let (a_payload, _) = a[3..].split_once('.').unwrap();
        let (_, b_tag) = b[3..].split_once('.').unwrap();
        let spliced = format!("v1.{a_payload}.{b_tag}");
        assert_eq!(
            signer().verify(&spliced, Utc::now()),
            Err(TokenError::BadSignature)
        );
    }

    #[test]
    fn a_token_from_another_secret_is_refused() {
        let other = PlaybackSigner::new("another-secret-that-is-also-long-enough").unwrap();
        let token = other.sign(&claims(Duration::hours(1)));
        assert_eq!(
            signer().verify(&token, Utc::now()),
            Err(TokenError::BadSignature)
        );
    }

    #[test]
    fn garbage_is_refused_without_panicking() {
        let huge = "v1.".to_string() + &"A".repeat(10_000);
        for bad in [
            "",
            "v1.",
            "v1..",
            "v2.abc.def",
            "v1.abc",
            "v1.!!!.???",
            "v1.AAAA.AAAA",
            huge.as_str(),
        ] {
            assert!(signer().verify(bad, Utc::now()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn short_secrets_are_rejected_and_debug_hides_the_key() {
        assert!(PlaybackSigner::new("short").is_err());
        assert_eq!(format!("{:?}", signer()), "PlaybackSigner(..)");
    }

    #[test]
    fn key_rotation_keeps_old_and_legacy_sessions_alive() {
        let old_secret = "old-playback-secret-that-is-long-enough";
        let new_secret = "new-playback-secret-that-is-long-enough";
        let c = claims(Duration::hours(1));
        let legacy = PlaybackSigner::new(old_secret).unwrap().sign(&c);
        let old = PlaybackSigner::from_keyring(&format!("1:{old_secret},2:{new_secret}"), 1)
            .unwrap()
            .sign(&c);
        let rotated =
            PlaybackSigner::from_keyring(&format!("1:{old_secret},2:{new_secret}"), 2).unwrap();
        assert!(rotated.sign(&c).starts_with("v2.2."));
        assert_eq!(rotated.verify(&legacy, Utc::now()), Ok(c));
        assert_eq!(rotated.verify(&old, Utc::now()), Ok(c));
    }

    #[test]
    fn unknown_or_tampered_key_ids_are_refused() {
        let ring = PlaybackSigner::from_keyring(
            "1:first-playback-secret-that-is-long-enough,2:second-playback-secret-that-is-long-enough",
            2,
        )
        .unwrap();
        let token = ring.sign(&claims(Duration::hours(1)));
        assert_eq!(
            ring.verify(&token.replacen("v2.2.", "v2.9.", 1), Utc::now()),
            Err(TokenError::BadSignature)
        );
    }

    /// One token, one string. If `v2.+2.…` or `v2.002.…` also verified, the same grant would have many spellings, and
    /// anything that remembers a token by its text (a deny-list, a log search, a cache key) could be walked around by
    /// respelling it. Every single-edit neighbour of a valid token must be refused.
    #[test]
    fn exactly_one_string_verifies_for_a_token() {
        let ring = PlaybackSigner::from_keyring(
            "1:first-playback-secret-that-is-long-enough,2:second-playback-secret-that-is-long-enough",
            2,
        )
        .unwrap();
        for signer in [signer(), ring] {
            let token = signer.sign(&claims(Duration::hours(1)));
            let now = Utc::now();
            let mut accepted = Vec::new();
            let mut try_it = |what: String, candidate: String| {
                if candidate != token && signer.verify(&candidate, now).is_ok() {
                    accepted.push(what);
                }
            };
            let chars: Vec<char> = (0u8..128).map(char::from).collect();
            for at in 0..=token.len() {
                for &c in &chars {
                    let mut inserted = token.clone();
                    inserted.insert(at, c);
                    try_it(format!("insert {c:?} at {at}"), inserted);
                    if at < token.len() {
                        let mut replaced = token.clone();
                        replaced.replace_range(at..at + 1, &c.to_string());
                        try_it(format!("replace {at} with {c:?}"), replaced);
                    }
                }
                if at < token.len() {
                    let mut removed = token.clone();
                    removed.remove(at);
                    try_it(format!("remove {at}"), removed);
                }
                try_it(format!("truncate to {at}"), token[..at].to_string());
            }
            assert!(
                accepted.is_empty(),
                "{} respellings of one token verify, for example {:?}",
                accepted.len(),
                &accepted[..accepted.len().min(5)]
            );
        }
    }
}
