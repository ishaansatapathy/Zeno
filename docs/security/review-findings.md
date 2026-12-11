# Security review findings

Findings from the Day 47 review, ranked, with what was done. Newest first. "Fixed" means a test fails without the fix.
The review is **not finished**: the modules and techniques not yet covered are listed at the end.

## Medium: an uploaded file's declared pixel shape could size the encoder's frames (fixed 12 Dec 2026)

The worker checked a video's stored width and height against `MAX_DIMENSION` (4096), but the encoder sizes its output
from the *displayed* shape (`scale=w=trunc(oh*dar/2)*2`, with `dar` taken from the file's sample aspect ratio). A
1280x720 file declaring non-square pixels of 100:1 passed every check and asked ffmpeg for frames about 128 000 pixels
wide: a few kilobytes of upload turned into an allocation of a hundred megabytes or more per frame. A ratio such as
`1e999:1` parses to infinity, so the aspect was infinite or not a number. This is a resource-exhaustion path for any
creator who can upload, bounded in practice only by the container's memory limit.

Fix: `validate` now refuses a displayed width that is not finite or above the same limit (`resolution_too_high`), or
under 2 pixels (`unsupported_media`), after rotation (`crates/worker/src/probe.rs`). Ordinary anamorphic footage (4:3)
still passes. Test: `a_declared_pixel_shape_cannot_inflate_the_output`, which fails with the guard removed. Not run
against real ffmpeg with a hostile file: the claim is about what the worker now lets reach it.

Also noted, not changed: a file with no readable duration passes the duration limit
(`a_missing_duration_falls_back_to_streams_and_is_otherwise_tolerated`). Time and output size are bounded elsewhere, but
that was not re-checked today.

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

## Checked, nothing found: secrets in the git history (12 Dec 2026)

gitleaks (v8.30.1, run in a container with the repository mounted read-only and no network) scanned all 472 commits. It
reported 7 findings; each was opened and none is a secret: a unit-test fixture, a made-up key in the restore-drill test,
the CI-only content key of the throw-away test database (44 characters, never used by a deployment, which generates its
own), and the Chrome extension's **public** key. They are allowed by path in `.gitleaks.toml`, with reasons, and CI now
repeats the scan on every push (`secrets` job), so a new finding fails the build. Checked that the scanner still catches
a planted token-shaped value with that configuration. Not covered: secrets that were never committed (a developer's own
`.env`, shell history), and rotation: nothing here proves old keys were rotated.

## Not reviewed yet

The threat model now exists (`threat-model.md`); it is an inventory built from the code and tests I read, not an outside
review. Still open: line-by-line review of auth, the key vault, key server, webhooks and the rate limiter (the tests
above cover their behaviour, not their code), fuzzing beyond the generated tests (`cargo-fuzz` is not installed here),
hostile real sample files for ffmpeg, a Content-Security-Policy for scripts and media (only framing is restricted), a
review of user-supplied URLs rendered as links, and the staging-only checks.
