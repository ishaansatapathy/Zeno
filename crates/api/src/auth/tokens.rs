use std::collections::BTreeMap;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use jsonwebtoken::errors::{Error as JwtError, ErrorKind};
use jsonwebtoken::{
    decode, decode_header, encode, Algorithm, DecodingKey, EncodingKey, Header, Validation,
};
use rand::rngs::OsRng;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeno_core::config::ConfigError;
use zeno_core::model::Role;

pub const ISSUER: &str = "zeno";
pub const AUDIENCE: &str = "zeno-api";
pub const ACCESS_TTL_MINUTES: i64 = 15;
const MAX_TOKEN_BYTES: usize = 4096;
const MAX_RETAINED_KEYS: usize = 4;

#[derive(Debug, Serialize, Deserialize)]
pub struct AccessClaims {
    pub sub: Uuid,
    pub role: Role,
    /// Session (refresh-token row) this access token was minted from.
    pub sid: Uuid,
    /// Session family, so revoking a session (logout, password reset, token theft) can cut
    /// off every access token it has minted.
    pub fid: Uuid,
    pub iss: String,
    pub aud: String,
    pub iat: i64,
    pub exp: i64,
}

/// Signs and verifies short-lived access tokens. Only HS256 is ever accepted, and issuer,
/// audience and expiry are all required, so a token minted for another purpose or with a
/// different algorithm header is rejected.
pub struct TokenKeys {
    encoding: EncodingKey,
    header: Header,
    decoding: BTreeMap<u8, DecodingKey>,
    validation: Validation,
}

impl TokenKeys {
    pub fn new(secret: &[u8]) -> Self {
        Self::build(
            secret,
            None,
            BTreeMap::from([(1, DecodingKey::from_secret(secret))]),
        )
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        match get("JWT_ACCESS_SECRETS") {
            Some(ring) if !ring.trim().is_empty() => {
                let active = get("JWT_ACCESS_ACTIVE")
                    .ok_or(ConfigError::Missing("JWT_ACCESS_ACTIVE"))?
                    .trim()
                    .parse()
                    .map_err(|_| Self::invalid_active())?;
                Self::from_keyring(&ring, active)
            }
            _ => {
                let secret =
                    get("JWT_ACCESS_SECRET").ok_or(ConfigError::Missing("JWT_ACCESS_SECRET"))?;
                if secret.len() < 32 {
                    return Err(ConfigError::Invalid {
                        name: "JWT_ACCESS_SECRET",
                        reason: "must be at least 32 bytes".into(),
                    });
                }
                Ok(Self::new(secret.as_bytes()))
            }
        }
    }

    pub fn from_keyring(raw: &str, active: u8) -> Result<Self, ConfigError> {
        let invalid = |reason: &str| ConfigError::Invalid {
            name: "JWT_ACCESS_SECRETS",
            reason: reason.into(),
        };
        let mut decoding = BTreeMap::new();
        let mut signing = None;
        for entry in raw.split(',').map(str::trim) {
            let (id, secret) = entry
                .split_once(':')
                .ok_or_else(|| invalid("expected comma-separated id:secret entries"))?;
            let id: u8 = id
                .parse()
                .ok()
                .filter(|id| *id != 0)
                .ok_or_else(|| invalid("key ids must be integers from 1 to 255"))?;
            if secret.len() < 32 {
                return Err(invalid("each secret must be at least 32 bytes"));
            }
            if decoding
                .insert(id, DecodingKey::from_secret(secret.as_bytes()))
                .is_some()
            {
                return Err(invalid("key ids must be unique"));
            }
            if decoding.len() > MAX_RETAINED_KEYS {
                return Err(invalid("at most four signing keys may be configured"));
            }
            if id == active {
                signing = Some(secret.as_bytes());
            }
        }
        let signing = signing.ok_or_else(Self::invalid_active)?;
        Ok(Self::build(signing, Some(active), decoding))
    }

    fn invalid_active() -> ConfigError {
        ConfigError::Invalid {
            name: "JWT_ACCESS_ACTIVE",
            reason: "must name a key in JWT_ACCESS_SECRETS".into(),
        }
    }

    fn build(secret: &[u8], id: Option<u8>, decoding: BTreeMap<u8, DecodingKey>) -> Self {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.set_issuer(&[ISSUER]);
        validation.set_audience(&[AUDIENCE]);
        validation.set_required_spec_claims(&["exp", "sub", "iss", "aud"]);
        validation.leeway = 5;
        let mut header = Header::new(Algorithm::HS256);
        header.kid = id.map(|id| id.to_string());
        Self {
            encoding: EncodingKey::from_secret(secret),
            header,
            decoding,
            validation,
        }
    }

    pub fn issue_access(
        &self,
        user_id: Uuid,
        role: Role,
        session_id: Uuid,
        family_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(String, DateTime<Utc>), JwtError> {
        let expires_at = now + Duration::minutes(ACCESS_TTL_MINUTES);
        let claims = AccessClaims {
            sub: user_id,
            role,
            sid: session_id,
            fid: family_id,
            iss: ISSUER.into(),
            aud: AUDIENCE.into(),
            iat: now.timestamp(),
            exp: expires_at.timestamp(),
        };
        let token = encode(&self.header, &claims, &self.encoding)?;
        Ok((token, expires_at))
    }

    pub fn verify_access(&self, token: &str) -> Result<AccessClaims, JwtError> {
        if token.len() > MAX_TOKEN_BYTES {
            return Err(ErrorKind::InvalidToken.into());
        }
        let header = decode_header(token)?;
        if header.alg != Algorithm::HS256 {
            return Err(ErrorKind::InvalidAlgorithm.into());
        }
        let verify =
            |key| decode::<AccessClaims>(token, key, &self.validation).map(|data| data.claims);
        if let Some(kid) = header.kid {
            let key = kid
                .parse::<u8>()
                .ok()
                .and_then(|id| self.decoding.get(&id))
                .ok_or(ErrorKind::InvalidToken)?;
            return verify(key);
        }
        // Kidless cookies can outlive a rolling deployment. A known kid never falls back.
        let mut last = ErrorKind::InvalidSignature.into();
        for key in self.decoding.values() {
            match verify(key) {
                Ok(claims) => return Ok(claims),
                Err(err) if matches!(err.kind(), ErrorKind::InvalidSignature) => last = err,
                Err(err) => return Err(err),
            }
        }
        Err(last)
    }
}

/// 256 bits from the OS CSPRNG, URL-safe, for refresh and emailed one-time tokens.
pub fn generate_opaque_token() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

/// Only this hash is stored. The inputs are high-entropy random strings, so a fast hash
/// is correct here (slow hashes are for human-chosen passwords).
pub fn hash_opaque_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";

    fn keys() -> TokenKeys {
        TokenKeys::new(SECRET)
    }

    #[test]
    fn rolling_rotation_accepts_legacy_cookies_then_retires_the_old_key() {
        let old = "legacy-fixture-secret-for-jwt-tests-1";
        let next = "rotated-fixture-secret-for-jwt-tests-2";
        let both = format!("1:{old},2:{next}");
        let legacy = TokenKeys::new(old.as_bytes());
        let prepared = TokenKeys::from_keyring(&both, 1).unwrap();
        let rotated = TokenKeys::from_keyring(&both, 2).unwrap();
        let retired = TokenKeys::from_keyring(&format!("2:{next}"), 2).unwrap();
        let user = Uuid::new_v4();
        let issue = |keys: &TokenKeys| {
            keys.issue_access(
                user,
                Role::Creator,
                Uuid::new_v4(),
                Uuid::new_v4(),
                Utc::now(),
            )
            .unwrap()
            .0
        };
        let before = issue(&legacy);
        let staged = issue(&prepared);
        let after = issue(&rotated);
        assert_eq!(decode_header(&after).unwrap().kid.as_deref(), Some("2"));
        assert_eq!(legacy.verify_access(&staged).unwrap().sub, user);
        assert_eq!(prepared.verify_access(&after).unwrap().sub, user);
        assert_eq!(rotated.verify_access(&before).unwrap().sub, user);
        assert_eq!(rotated.verify_access(&staged).unwrap().sub, user);
        assert_eq!(retired.verify_access(&after).unwrap().sub, user);
        assert!(retired.verify_access(&before).is_err() && retired.verify_access(&staged).is_err());

        // A token signed by a retained key cannot claim a different version.
        let claims = legacy.verify_access(&before).unwrap();
        let mut forged_header = Header::new(Algorithm::HS256);
        for id in ["2", "99"] {
            forged_header.kid = Some(id.into());
            let mismatched = encode(
                &forged_header,
                &claims,
                &EncodingKey::from_secret(old.as_bytes()),
            )
            .unwrap();
            assert!(rotated.verify_access(&mismatched).is_err());
        }
        assert!(TokenKeys::from_keyring(&format!("1:{old},1:{next}"), 1).is_err());
        assert!(TokenKeys::from_keyring(&both, 3).is_err());
    }

    #[test]
    fn issued_token_round_trips() {
        let (user, session, family) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let (token, _) = keys()
            .issue_access(user, Role::Creator, session, family, Utc::now())
            .unwrap();
        let claims = keys().verify_access(&token).unwrap();
        assert_eq!(claims.sub, user);
        assert_eq!(claims.sid, session);
        assert_eq!(claims.fid, family);
        assert_eq!(claims.role, Role::Creator);
    }

    #[test]
    fn expired_token_is_rejected() {
        let long_ago = Utc::now() - Duration::hours(2);
        let (token, _) = keys()
            .issue_access(
                Uuid::new_v4(),
                Role::Student,
                Uuid::new_v4(),
                Uuid::new_v4(),
                long_ago,
            )
            .unwrap();
        assert!(keys().verify_access(&token).is_err());
    }

    #[test]
    fn token_signed_with_another_secret_is_rejected() {
        let (token, _) = TokenKeys::new(b"ffffffffffffffffffffffffffffffff")
            .issue_access(
                Uuid::new_v4(),
                Role::Admin,
                Uuid::new_v4(),
                Uuid::new_v4(),
                Utc::now(),
            )
            .unwrap();
        assert!(keys().verify_access(&token).is_err());
    }

    #[test]
    fn tampered_payload_is_rejected() {
        let (token, _) = keys()
            .issue_access(
                Uuid::new_v4(),
                Role::Student,
                Uuid::new_v4(),
                Uuid::new_v4(),
                Utc::now(),
            )
            .unwrap();
        let mut parts: Vec<String> = token.split('.').map(str::to_owned).collect();
        let forged = URL_SAFE_NO_PAD.encode(
            br#"{"sub":"00000000-0000-0000-0000-000000000000","role":"admin","sid":"00000000-0000-0000-0000-000000000000","fid":"00000000-0000-0000-0000-000000000000","iss":"zeno","aud":"zeno-api","iat":0,"exp":9999999999}"#,
        );
        parts[1] = forged;
        assert!(keys().verify_access(&parts.join(".")).is_err());
    }

    #[test]
    fn other_algorithms_are_rejected_even_with_the_right_secret() {
        let claims = AccessClaims {
            sub: Uuid::new_v4(),
            role: Role::Admin,
            sid: Uuid::new_v4(),
            fid: Uuid::new_v4(),
            iss: ISSUER.into(),
            aud: AUDIENCE.into(),
            iat: Utc::now().timestamp(),
            exp: (Utc::now() + Duration::minutes(5)).timestamp(),
        };
        let token = encode(
            &Header::new(Algorithm::HS512),
            &claims,
            &EncodingKey::from_secret(SECRET),
        )
        .unwrap();
        assert!(keys().verify_access(&token).is_err());
    }

    #[test]
    fn unsigned_none_algorithm_token_is_rejected() {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(
            br#"{"sub":"00000000-0000-0000-0000-000000000000","role":"admin","sid":"00000000-0000-0000-0000-000000000000","fid":"00000000-0000-0000-0000-000000000000","iss":"zeno","aud":"zeno-api","iat":0,"exp":9999999999}"#,
        );
        assert!(keys()
            .verify_access(&format!("{header}.{payload}."))
            .is_err());
    }

    #[test]
    fn wrong_audience_or_issuer_is_rejected() {
        for (iss, aud) in [("zeno", "someone-else"), ("someone-else", "zeno-api")] {
            let claims = AccessClaims {
                sub: Uuid::new_v4(),
                role: Role::Student,
                sid: Uuid::new_v4(),
                fid: Uuid::new_v4(),
                iss: iss.into(),
                aud: aud.into(),
                iat: Utc::now().timestamp(),
                exp: (Utc::now() + Duration::minutes(5)).timestamp(),
            };
            let token = encode(
                &Header::new(Algorithm::HS256),
                &claims,
                &EncodingKey::from_secret(SECRET),
            )
            .unwrap();
            assert!(keys().verify_access(&token).is_err(), "{iss}/{aud}");
        }
    }

    #[test]
    fn garbage_is_rejected_without_panicking() {
        for junk in ["", "a.b.c", "....", "Bearer x", "\u{0}"] {
            assert!(keys().verify_access(junk).is_err());
        }
    }

    #[test]
    fn opaque_tokens_are_long_unique_and_hash_deterministically() {
        let a = generate_opaque_token();
        let b = generate_opaque_token();
        assert_eq!(a.len(), 43);
        assert_ne!(a, b);
        assert_eq!(hash_opaque_token(&a), hash_opaque_token(&a));
        assert_ne!(hash_opaque_token(&a), hash_opaque_token(&b));
        assert_eq!(hash_opaque_token(&a).len(), 32);
    }
}
