//! What an ID token from Google says, and whether it says it about this sign-in.
//!
//! The token comes straight from Google's token endpoint over TLS, so its signature is not checked (OpenID Connect
//! Core 3.1.3.7, rule 6). Everything else the specification asks for is: who issued it, that it was made for Zeno's
//! client, that it has not expired, and that it carries the nonce this attempt sent.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::Deserialize;
use sha2::{Digest, Sha256};

const ISSUERS: [&str; 2] = ["https://accounts.google.com", "accounts.google.com"];
/// How far apart Google's clock and ours may be.
const CLOCK_SKEW_SECS: i64 = 300;
const MAX_SUBJECT_CHARS: usize = 255;
const MAX_EMAIL_CHARS: usize = 254;
const MAX_NAME_CHARS: usize = 80;
/// Addresses Google itself runs, so it answers for who holds them.
const GOOGLE_MAIL_DOMAINS: [&str; 2] = ["gmail.com", "googlemail.com"];

/// The person Google says signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleIdentity {
    /// Google's id for the person: never reused, never changes.
    pub subject: String,
    /// Lower case. Absent if the token carried none.
    pub email: Option<String>,
    pub email_verified: bool,
    /// As the person wrote it in their Google account, trimmed to what an account name may be. May be absent.
    pub name: Option<String>,
    /// The Google Workspace domain the account belongs to, if it belongs to one.
    pub hosted_domain: Option<String>,
}

impl GoogleIdentity {
    /// Whether Google answers for whoever holds the address today: it has verified it, and the address is Gmail or
    /// belongs to the Workspace domain the account is part of. Google has verified other addresses at some point, but
    /// a verification from years ago says nothing about who reads that mailbox now.
    pub fn vouches_for_address(&self) -> bool {
        let Some(email) = self.email.as_deref().filter(|_| self.email_verified) else {
            return false;
        };
        let Some((_, domain)) = email.rsplit_once('@') else {
            return false;
        };
        GOOGLE_MAIL_DOMAINS.contains(&domain)
            || self
                .hosted_domain
                .as_deref()
                .is_some_and(|hd| hd.eq_ignore_ascii_case(domain))
    }

    /// The address, only if Google has verified it.
    pub fn verified_email(&self) -> Option<&str> {
        self.email.as_deref().filter(|_| self.email_verified)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClaimsError {
    #[error("the ID token is not a readable JWT")]
    Malformed,
    #[error("the ID token was issued by {0:?}, not Google")]
    Issuer(String),
    #[error("the ID token was made for another client")]
    Audience,
    #[error("the ID token has expired")]
    Expired,
    #[error("the ID token says it was issued in the future")]
    IssuedLater,
    #[error("the ID token answers another sign-in (the nonce differs)")]
    Nonce,
    #[error("the ID token names no usable subject")]
    Subject,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
struct Raw {
    iss: String,
    aud: Audience,
    azp: Option<String>,
    sub: String,
    exp: i64,
    iat: i64,
    nonce: Option<String>,
    email: Option<String>,
    #[serde(default)]
    email_verified: Option<serde_json::Value>,
    name: Option<String>,
    hd: Option<String>,
}

/// Reads `id_token` and checks it is Google's answer to the sign-in that sent `nonce`, for `client_id`, at `now`
/// (seconds since the epoch).
pub fn verify(
    id_token: &str,
    client_id: &str,
    nonce: &str,
    now: i64,
) -> Result<GoogleIdentity, ClaimsError> {
    let mut parts = id_token.split('.');
    let (Some(_header), Some(payload), Some(_signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(ClaimsError::Malformed);
    };
    let bytes = URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .map_err(|_| ClaimsError::Malformed)?;
    let raw: Raw = serde_json::from_slice(&bytes).map_err(|_| ClaimsError::Malformed)?;

    if !ISSUERS.contains(&raw.iss.as_str()) {
        return Err(ClaimsError::Issuer(raw.iss.chars().take(80).collect()));
    }
    let audience_ok = match &raw.aud {
        Audience::One(aud) => aud == client_id,
        // Several audiences: Zeno must be one of them, and the party the token was issued to.
        Audience::Many(auds) => {
            auds.iter().any(|aud| aud == client_id)
                && (auds.len() == 1 || raw.azp.as_deref() == Some(client_id))
        }
    };
    if !audience_ok || raw.azp.as_deref().is_some_and(|azp| azp != client_id) {
        return Err(ClaimsError::Audience);
    }
    if raw.exp + CLOCK_SKEW_SECS <= now {
        return Err(ClaimsError::Expired);
    }
    if raw.iat > now + CLOCK_SKEW_SECS {
        return Err(ClaimsError::IssuedLater);
    }
    if !raw.nonce.as_deref().is_some_and(|sent| same(sent, nonce)) {
        return Err(ClaimsError::Nonce);
    }
    let subject = raw.sub;
    if subject.is_empty()
        || subject.chars().count() > MAX_SUBJECT_CHARS
        || subject.chars().any(char::is_control)
    {
        return Err(ClaimsError::Subject);
    }

    let email = raw
        .email
        .map(|email| crate::auth::validation::normalize_email(&email))
        .filter(|email| {
            // The address alone: the validator would also take `Name <a@b.c>`.
            email.chars().count() <= MAX_EMAIL_CHARS
                && !email.contains(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
                && crate::auth::validation::email(email).is_ok()
        });
    // Google sends a boolean; some older tokens carried the string "true".
    let email_verified = match raw.email_verified {
        Some(serde_json::Value::Bool(verified)) => verified,
        Some(serde_json::Value::String(text)) => text == "true",
        _ => false,
    };
    let name = raw
        .name
        .map(|name| {
            name.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_NAME_CHARS)
                .collect::<String>()
        })
        .filter(|name| !name.is_empty());
    let hosted_domain = raw
        .hd
        .map(|hd| hd.trim().to_ascii_lowercase())
        .filter(|hd| !hd.is_empty());
    Ok(GoogleIdentity {
        subject,
        email,
        email_verified,
        name,
        hosted_domain,
    })
}

/// Compares two secrets in time that does not depend on where they differ.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (Sha256::digest(a.as_bytes()), Sha256::digest(b.as_bytes()));
    a.iter()
        .zip(b.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

/// An unsigned token carrying `claims`, as tests hand one to the stand-in for Google.
pub fn unsigned_token(claims: &serde_json::Value) -> String {
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    let payload = URL_SAFE_NO_PAD.encode(claims.to_string());
    format!("{header}.{payload}.c2lnbmF0dXJl")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const CLIENT: &str = "1234-abc.apps.googleusercontent.com";
    const NONCE: &str = "a-nonce-of-some-length";
    const NOW: i64 = 1_800_000_000;

    fn claims() -> serde_json::Value {
        json!({
            "iss": "https://accounts.google.com",
            "aud": CLIENT,
            "azp": CLIENT,
            "sub": "110169484474386276334",
            "email": "Asha.Rao@Gmail.com",
            "email_verified": true,
            "name": "  Asha   Rao ",
            "iat": NOW - 10,
            "exp": NOW + 3600,
            "nonce": NONCE,
        })
    }

    fn check(claims: &serde_json::Value) -> Result<GoogleIdentity, ClaimsError> {
        verify(&unsigned_token(claims), CLIENT, NONCE, NOW)
    }

    fn with(key: &str, value: serde_json::Value) -> serde_json::Value {
        let mut claims = claims();
        claims[key] = value;
        claims
    }

    #[test]
    fn a_good_token_says_who_signed_in() {
        let identity = check(&claims()).unwrap();
        assert_eq!(identity.subject, "110169484474386276334");
        assert_eq!(identity.email.as_deref(), Some("asha.rao@gmail.com"));
        assert!(identity.email_verified);
        assert_eq!(identity.name.as_deref(), Some("Asha Rao"));
        assert!(identity.vouches_for_address());
        // Both spellings of Google's issuer, and the old string form of the flag.
        assert!(check(&with("iss", json!("accounts.google.com"))).is_ok());
        assert!(
            check(&with("email_verified", json!("true")))
                .unwrap()
                .email_verified
        );
    }

    #[test]
    fn a_token_for_someone_else_or_another_time_is_refused() {
        assert_eq!(
            check(&with("iss", json!("https://evil.example"))),
            Err(ClaimsError::Issuer("https://evil.example".into()))
        );
        assert_eq!(
            check(&with("aud", json!("other.apps.googleusercontent.com"))),
            Err(ClaimsError::Audience)
        );
        assert_eq!(
            check(&with("azp", json!("other.apps.googleusercontent.com"))),
            Err(ClaimsError::Audience)
        );
        let mut shared = with("aud", json!([CLIENT, "other"]));
        shared.as_object_mut().unwrap().remove("azp");
        assert_eq!(check(&shared), Err(ClaimsError::Audience));
        assert!(check(&with("aud", json!([CLIENT]))).is_ok());
        assert_eq!(
            check(&with("exp", json!(NOW - CLOCK_SKEW_SECS))),
            Err(ClaimsError::Expired)
        );
        assert!(
            check(&with("exp", json!(NOW - 10))).is_ok(),
            "a little clock difference is allowed"
        );
        assert_eq!(
            check(&with("iat", json!(NOW + CLOCK_SKEW_SECS + 1))),
            Err(ClaimsError::IssuedLater)
        );
        assert_eq!(
            check(&with("nonce", json!("another-nonce-entirely"))),
            Err(ClaimsError::Nonce)
        );
        let mut no_nonce = claims();
        no_nonce.as_object_mut().unwrap().remove("nonce");
        assert_eq!(check(&no_nonce), Err(ClaimsError::Nonce));
        assert_eq!(check(&with("sub", json!(""))), Err(ClaimsError::Subject));
        assert_eq!(
            check(&with("sub", json!("x".repeat(256)))),
            Err(ClaimsError::Subject)
        );
    }

    #[test]
    fn what_is_not_a_token_is_malformed() {
        for junk in [
            "",
            "one.two",
            "a.b.c.d",
            "a.%%%.c",
            &format!("a.{}.c", URL_SAFE_NO_PAD.encode("not json")),
            &format!("a.{}.c", URL_SAFE_NO_PAD.encode(r#"{"iss":"x"}"#)),
        ] {
            assert_eq!(
                verify(junk, CLIENT, NONCE, NOW),
                Err(ClaimsError::Malformed),
                "{junk}"
            );
        }
    }

    #[test]
    fn google_answers_only_for_gmail_and_its_own_workspace_domains() {
        let identity = |email: &str, verified: bool, hd: Option<&str>| {
            let mut claims = with("email", json!(email));
            claims["email_verified"] = json!(verified);
            if let Some(hd) = hd {
                claims["hd"] = json!(hd);
            }
            check(&claims).unwrap()
        };
        assert!(identity("a@gmail.com", true, None).vouches_for_address());
        assert!(identity("a@googlemail.com", true, None).vouches_for_address());
        assert!(!identity("a@gmail.com", false, None).vouches_for_address());
        assert!(identity("a@school.edu", true, Some("School.edu")).vouches_for_address());
        // Verified once, but not an address Google runs: the mailbox may be someone else's now.
        assert!(!identity("a@school.edu", true, None).vouches_for_address());
        assert!(!identity("a@school.edu", true, Some("other.edu")).vouches_for_address());
        assert_eq!(
            identity("a@school.edu", true, None).verified_email(),
            Some("a@school.edu")
        );
        assert_eq!(identity("a@school.edu", false, None).verified_email(), None);
    }

    #[test]
    fn names_and_addresses_are_tidied_or_dropped() {
        let long = check(&with("name", json!("A".repeat(200)))).unwrap();
        assert_eq!(long.name.unwrap().chars().count(), MAX_NAME_CHARS);
        assert_eq!(check(&with("name", json!("   "))).unwrap().name, None);
        assert_eq!(
            check(&with("name", json!("Asha\u{0007}Rao")))
                .unwrap()
                .name
                .as_deref(),
            Some("AshaRao")
        );
        assert_eq!(
            check(&with("email", json!("not an address")))
                .unwrap()
                .email,
            None
        );
        let mut no_email = claims();
        no_email.as_object_mut().unwrap().remove("email");
        let identity = check(&no_email).unwrap();
        assert_eq!(identity.email, None);
        assert!(!identity.vouches_for_address());
    }

    #[test]
    fn secrets_compare_equal_only_when_equal() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
        assert!(!same("", "a"));
    }
}
