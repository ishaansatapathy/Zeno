//! How a viewer's player is allowed to fetch a video segment.
//!
//! The playlist rewriter asks a [`SegmentSigner`] for the address of each segment. Two exist:
//! - [`S3Store`](crate::storage::S3Store): a presigned URL straight to the private bucket (what runs today, and what a
//!   deployment without a CDN keeps using).
//! - [`CdnSigner`]: an address on the CDN's own host, carrying an expiring HMAC token. The CDN pulls from the bucket,
//!   which then needs to be readable only by the CDN, and checks the token at the edge ([`CdnSigner::verify`] is the
//!   reference for that check, and what the tests hold the format to).
//!
//! The token covers the *path* and the expiry, so changing either one invalidates it. It does not cover the host or the
//! query string's order, so a CDN rule must key its cache on the path alone, never on the token: otherwise every viewer
//! would miss the cache. Tokens are bearer secrets for a few minutes: they must not be logged (the server's logs record
//! the path only, never the query).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::hmac;
use url::Url;

/// Something that can turn an object key into an address a player may GET for `ttl`.
pub trait SegmentSigner: Send + Sync {
    fn sign(&self, key: &str, ttl: Duration) -> Url;
}

/// Why a CDN token was refused. Kept apart so an edge can log the class without the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenDenied {
    Missing,
    Expired,
    BadSignature,
}

/// Signs addresses on a CDN host. `base` is the CDN's public origin and optional path prefix; the object key is appended.
#[derive(Clone)]
pub struct CdnSigner {
    base: Url,
    key: hmac::Key,
    slack: Duration,
}

/// Fewest bytes of shared secret accepted: the HMAC is only as strong as this.
pub const MIN_SECRET_BYTES: usize = 32;

impl CdnSigner {
    /// `slack` is how far past its expiry a token is still honoured when *verifying*: the CDN's clock and ours differ.
    /// It is not added to what is signed, so a token never claims to live longer than asked.
    pub fn new(base: Url, secret: &[u8], slack: Duration) -> Result<Self, String> {
        if secret.len() < MIN_SECRET_BYTES {
            return Err(format!(
                "the token secret must be at least {MIN_SECRET_BYTES} bytes"
            ));
        }
        if base.cannot_be_a_base() || base.query().is_some() || base.fragment().is_some() {
            return Err(
                "the CDN address must be an origin with an optional path, and no query".into(),
            );
        }
        Ok(Self {
            base,
            key: hmac::Key::new(hmac::HMAC_SHA256, secret),
            slack,
        })
    }

    /// The signed address for `key`, expiring `ttl` after `now` (seconds since the epoch). Separate from [`sign`] so tests
    /// need no clock.
    ///
    /// [`sign`]: SegmentSigner::sign
    pub fn sign_at(&self, key: &str, ttl: Duration, now: u64) -> Url {
        let expires = now.saturating_add(ttl.as_secs().max(1));
        let mut url = self.base.clone();
        url.path_segments_mut()
            .expect("checked to be a base in new")
            .pop_if_empty()
            .extend(key.split('/'));
        let signature = self.signature(url.path(), expires);
        url.query_pairs_mut()
            .append_pair("exp", &expires.to_string())
            .append_pair("sig", &signature);
        url
    }

    /// What an edge does with a request: `path` is the request's path as received (still percent-encoded), `exp` and `sig`
    /// the two query values. `now` is seconds since the epoch.
    pub fn verify(
        &self,
        path: &str,
        exp: Option<&str>,
        sig: Option<&str>,
        now: u64,
    ) -> Result<(), TokenDenied> {
        let (Some(exp), Some(sig)) = (exp, sig) else {
            return Err(TokenDenied::Missing);
        };
        // `u64::parse` also takes "+1300" and "01300", which would be a second spelling of the same grant.
        let canonical = !exp.is_empty()
            && exp.bytes().all(|b| b.is_ascii_digit())
            && (exp == "0" || !exp.starts_with('0'));
        let Some(expires) = canonical.then(|| exp.parse::<u64>().ok()).flatten() else {
            return Err(TokenDenied::BadSignature);
        };
        let Ok(provided) = URL_SAFE_NO_PAD.decode(sig) else {
            return Err(TokenDenied::BadSignature);
        };
        // The signature is checked first, in constant time: a forged expiry must not be told apart from a forged signature.
        hmac::verify(
            &self.key,
            Self::message(path, expires).as_bytes(),
            &provided,
        )
        .map_err(|_| TokenDenied::BadSignature)?;
        if now > expires.saturating_add(self.slack.as_secs()) {
            return Err(TokenDenied::Expired);
        }
        Ok(())
    }

    fn signature(&self, path: &str, expires: u64) -> String {
        let tag = hmac::sign(&self.key, Self::message(path, expires).as_bytes());
        URL_SAFE_NO_PAD.encode(tag.as_ref())
    }

    fn message(path: &str, expires: u64) -> String {
        format!("{path}\n{expires}")
    }
}

impl SegmentSigner for CdnSigner {
    fn sign(&self, key: &str, ttl: Duration) -> Url {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        self.sign_at(key, ttl, now)
    }
}

impl std::fmt::Debug for CdnSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CdnSigner")
            .field("base", &self.base.as_str())
            .field("slack", &self.slack)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &[u8] = b"0123456789abcdef0123456789abcdef";

    fn signer() -> CdnSigner {
        CdnSigner::new(
            Url::parse("https://cdn.example.com/media").unwrap(),
            SECRET,
            Duration::from_secs(30),
        )
        .unwrap()
    }

    fn parts(url: &Url) -> (String, String, String) {
        let get = |name: &str| {
            url.query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
                .unwrap()
        };
        (url.path().to_owned(), get("exp"), get("sig"))
    }

    #[test]
    fn a_fresh_token_verifies_and_puts_the_object_under_the_cdn_host() {
        let url = signer().sign_at(
            "videos/abc/720p/seg_001.ts",
            Duration::from_secs(300),
            1_000,
        );
        assert_eq!(url.host_str(), Some("cdn.example.com"));
        let (path, exp, sig) = parts(&url);
        assert_eq!(path, "/media/videos/abc/720p/seg_001.ts");
        assert_eq!(exp, "1300");
        assert_eq!(
            signer().verify(&path, Some(&exp), Some(&sig), 1_001),
            Ok(())
        );
        assert_eq!(
            signer().verify(&path, Some(&exp), Some(&sig), 1_300),
            Ok(())
        );
    }

    #[test]
    fn expiry_is_enforced_with_slack_for_clock_skew() {
        let url = signer().sign_at("v/a.ts", Duration::from_secs(60), 1_000);
        let (path, exp, sig) = parts(&url);
        // 1060 is the expiry; 30 s of slack covers a CDN clock that runs behind.
        assert_eq!(
            signer().verify(&path, Some(&exp), Some(&sig), 1_090),
            Ok(())
        );
        assert_eq!(
            signer().verify(&path, Some(&exp), Some(&sig), 1_091),
            Err(TokenDenied::Expired)
        );
    }

    #[test]
    fn changing_the_path_or_the_expiry_or_the_signature_is_refused() {
        let url = signer().sign_at("v/a.ts", Duration::from_secs(60), 1_000);
        let (path, exp, sig) = parts(&url);
        let other = path.replace("a.ts", "b.ts");
        assert_eq!(
            signer().verify(&other, Some(&exp), Some(&sig), 1_001),
            Err(TokenDenied::BadSignature)
        );
        // Extending the lifetime by hand does not work.
        assert_eq!(
            signer().verify(&path, Some("9999999999"), Some(&sig), 1_001),
            Err(TokenDenied::BadSignature)
        );
        let mut flipped = sig.clone().into_bytes();
        flipped[0] = if flipped[0] == b'A' { b'B' } else { b'A' };
        let flipped = String::from_utf8(flipped).unwrap();
        assert_eq!(
            signer().verify(&path, Some(&exp), Some(&flipped), 1_001),
            Err(TokenDenied::BadSignature)
        );
        assert_eq!(
            signer().verify(&path, Some("not-a-number"), Some(&sig), 1_001),
            Err(TokenDenied::BadSignature)
        );
        assert_eq!(
            signer().verify(&path, Some(&exp), Some("%%%"), 1_001),
            Err(TokenDenied::BadSignature)
        );
    }

    #[test]
    fn a_token_has_one_spelling() {
        let url = signer().sign_at("v/a.ts", Duration::from_secs(60), 1_000);
        let (path, exp, sig) = parts(&url);
        assert_eq!(exp, "1060");
        for respelled in [
            "+1060", "01060", "001060", "1060 ", " 1060", "1060.0", "1_060",
        ] {
            assert_eq!(
                signer().verify(&path, Some(respelled), Some(&sig), 1_001),
                Err(TokenDenied::BadSignature),
                "{respelled:?}"
            );
        }
        // The signature too: the base64 text must be the canonical one, not a respelling of its last character.
        let mut last = sig.clone();
        last.pop();
        for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_".chars() {
            let mut candidate = last.clone();
            candidate.push(c);
            if candidate != sig {
                assert_ne!(
                    signer().verify(&path, Some(&exp), Some(&candidate), 1_001),
                    Ok(()),
                    "{candidate}"
                );
            }
        }
    }

    #[test]
    fn a_missing_token_is_reported_as_missing() {
        assert_eq!(
            signer().verify("/media/v/a.ts", None, None, 0),
            Err(TokenDenied::Missing)
        );
        assert_eq!(
            signer().verify("/media/v/a.ts", Some("1"), None, 0),
            Err(TokenDenied::Missing)
        );
    }

    #[test]
    fn another_secret_does_not_verify() {
        let url = signer().sign_at("v/a.ts", Duration::from_secs(60), 1_000);
        let (path, exp, sig) = parts(&url);
        let other = CdnSigner::new(
            Url::parse("https://cdn.example.com/media").unwrap(),
            b"ffffffffffffffffffffffffffffffff",
            Duration::from_secs(30),
        )
        .unwrap();
        assert_eq!(
            other.verify(&path, Some(&exp), Some(&sig), 1_001),
            Err(TokenDenied::BadSignature)
        );
    }

    #[test]
    fn odd_object_keys_are_encoded_into_the_path_and_still_verify() {
        let url = signer().sign_at("videos/a b/seg#1?.ts", Duration::from_secs(60), 1_000);
        // The raw request path is what an edge sees, encoded; the token was made over exactly that.
        let (path, exp, sig) = parts(&url);
        assert!(!path.contains(' ') && !path.contains('#') && !path.contains('?'));
        assert_eq!(
            signer().verify(&path, Some(&exp), Some(&sig), 1_001),
            Ok(())
        );
    }

    #[test]
    fn weak_secrets_and_bad_bases_are_refused_and_debug_hides_the_secret() {
        let base = Url::parse("https://cdn.example.com").unwrap();
        assert!(CdnSigner::new(base.clone(), b"short", Duration::ZERO).is_err());
        assert!(CdnSigner::new(
            Url::parse("https://cdn.example.com/?x=1").unwrap(),
            SECRET,
            Duration::ZERO
        )
        .is_err());
        assert!(!format!("{:?}", signer()).contains("0123456789abcdef"));
    }

    #[test]
    fn a_zero_ttl_still_expires_after_a_second_not_in_the_past() {
        let url = signer().sign_at("v/a.ts", Duration::ZERO, 1_000);
        assert_eq!(parts(&url).1, "1001");
    }
}
