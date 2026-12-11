# Security review findings

Findings from the Day 47 review, ranked, with what was done. Newest first. "Fixed" means a test fails without the fix.
The review is **not finished**: the modules and techniques not yet covered are listed at the end.

## Low: a stored playlist could smuggle an address past the rewriter in a line break (fixed 12 Dec 2026)

`str::lines` splits on `\n` only. A tag line holding a lone `\r` (or U+0085, U+2028, U+2029, or NUL) passed the rewriter
untouched, and a player such as hls.js treats `\r` as the end of a line: `#EXTINF:6\rhttps://evil.example/x.ts` would be
read as a tag and then a segment address the rewriter never inspected. This needs a tampered or corrupted object in
storage (the worker never writes one), which is exactly what the rewriter says it defends against, so this was a hole in
its own promise. Not tried against a real player; the claim is about what the rewriter let through.

Fix: a line with any control or line-break character is refused (`RewriteError::ControlCharacter`, in both
`rewrite_media` and `rewrite_master`). Tests: 20 000 generated media playlists and 10 000 master playlists, mixing worker
output, hostile lines and byte mutations; every accepted result must hold only our own addresses and no control
character. Both tests fail without the fix. The generator is a seeded xorshift, so a failure prints the seed.

## Medium: any site could put a Zeno page in a frame (fixed 10 Dec 2026)

The web app sent neither `Content-Security-Policy: frame-ancestors` nor `X-Frame-Options`. A hostile page could load the
dashboard invisibly over its own buttons, and a signed-in person's clicks would land on ours (clickjacking). Whether the
session cookie travels into such a frame depends on its `SameSite` setting and the browser, so this was not demonstrated
end to end; the missing protection was.

Fix: every route now refuses framing (`web/next.config.mjs`). Test: `web/lib/headers.test.ts`; the smoke test checks it
through the edge. The extension frames only its own page, so nothing of ours is affected. If creators are ever meant to
embed a player, that needs its own route with an explicit list of allowed sites.

## Checked, nothing found (10 Dec 2026)

- **Open redirect through `?next=`:** only same-site paths are honoured (`web/lib/next-path.ts`, with tests).
- **Raw HTML in the web app:** no `dangerouslySetInnerHTML`, `innerHTML`, `eval` or `new Function` under `web/app`,
  `web/components` or `web/lib`. This is a search for sinks, not a full XSS review.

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
a full Content-Security-Policy (scripts, media, connections: only framing is restricted so far), and a review of
user-supplied URLs rendered as links.
