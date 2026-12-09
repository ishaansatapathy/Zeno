# Security review findings

Findings from the Day 47 review, ranked, with what was done. Newest first. "Fixed" means a test fails without the fix.
The review is **not finished**: the modules and techniques not yet covered are listed at the end.

## Low: one playback or CDN token had several spellings (fixed 9 Dec 2026)

`u8::parse` and `u64::parse` accept `+2` and `02`. A playback token signs the key id's *number*, not its text, so
`v2.+2.<payload>.<tag>` and `v2.02.<payload>.<tag>` verified exactly as `v2.2.<payload>.<tag>` did; the CDN token's
`exp` had the same property (`+1060`, `01060`). This is not a forgery: the signature still has to be valid. It matters
because anything that remembers a token by its text (a deny-list, a log search, a cache key) can be walked around by
respelling it.

Fix: only the canonical decimal spelling is accepted (`crates/core/src/playback.rs`, `crates/core/src/delivery.rs`).
Tests: `exactly_one_string_verifies_for_a_token` tries every single-character insertion, replacement and removal (ASCII)
and every truncation of a token, for both signer formats; `a_token_has_one_spelling` does the same for the CDN token's
expiry and signature. Access-token (JWT) `kid` is not affected: it sits inside the signed header.

## Not reviewed yet

Threat model (`threat-model.md` does not exist), line-by-line review of auth, the key vault, key server, webhooks, ffmpeg
invocation, the playlist rewriter, presign/storage and the rate limiter, fuzzing of the playlist rewriter and ffprobe
parsing (needs `cargo-fuzz`, which is not installed here), ffmpeg input hardening samples, a history-wide secrets scan,
CSP, and the web XSS and open-redirect review.
