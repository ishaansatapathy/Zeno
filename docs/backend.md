# Backend reference

The HTTP API, worker, key server and their guarantees, as built. The product and the architecture
they serve are in the [README](../README.md); the plan of record is
[Zeno_Product_and_Technical_Plan.pdf](Zeno_Product_and_Technical_Plan.pdf).

Money is integer minor units, never floats. Today the code prices in paise and settles through
Razorpay, behind a provider trait (`zeno_core::payments`) so nothing else depends on the provider;
more currencies and providers are planned (see the README roadmap).

## OpenAPI document

The API is described as an OpenAPI 3.1 document, committed as [`openapi.json`](openapi.json). The web
app generates its types from it, so a change to the API that the web app has not caught up with is a
type error, not a surprise in production (see [web.md](web.md)). So far it covers the auth API, the
recordings library (create, list, get, rename, delete), a recording's share links (create, list,
revoke), the three routes that upload a recording while it is being made, and comments; other areas are added as the
web app and the extension start to use them. The routes that exist but are not
described yet (attaching a video, view counts, and the visitor's side of a share link) are named in
`NOT_DESCRIBED_YET` in `tests/openapi.rs`: a new route that is neither documented nor on that list
fails the build, and the list can only shrink.

The description is written next to the code (`#[utoipa::path]` on each handler, `#[derive(ToSchema)]`
on each type; `crates/api/src/openapi.rs` collects them), so it is compiled with the handlers and
cannot name a type that is gone. What the compiler cannot check, `tests/openapi.rs` does:

* the committed file is exactly what the code produces. After changing the API, regenerate it with
  `UPDATE_OPENAPI=1 cargo test -p zeno-api --test openapi`, then `npm run api:types` in `web/` and
  in `extension/`;
* every route in the routers is in the document or on the not-yet-described list, and everything in
  the document is a real route;
* the limits it states (password and name lengths) are the ones the validation enforces, and the
  words a field may hold (a recording's source, visibility and status, a link's state) are listed
  from the same constants the API validates and answers with;
* **every real response is one the document lists**: the tests drive sign-up, confirmation,
  sign-in, refresh, sign-out, forgot and reset, the whole library (signed out, a student, every way
  to create, page, rename, conflict, share, revoke and delete), rate limiting, and every shared
  failure (malformed JSON, wrong media type, too large, a foreign `Origin`) on every operation, and check each
  response's status, its declared headers (`Set-Cookie`, `Retry-After`) and that its body validates
  against the schema the document gives for it;
* endpoint-specific responses are exercised individually, with exceptions for `500` and `503`.
  The common ingress `429` response is exercised through real route middleware.

Errors always have the shape `{"error": {"code", "message", "fields"?}}`. Valid JSON of the wrong
shape (or with an unknown field) is `422 invalid_request`; a failed field check is
`422 validation_failed` with `fields`; unreadable JSON is `400 invalid_request`.

## Auth API

Cookie-based (`HttpOnly`, `SameSite=Lax`): a 15-minute access JWT plus a rotating 30-day refresh token that is only sent to `/v1/auth/*`.

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/auth/register` | Create a student or creator account; always answers `202` so it can't be used to discover who is registered. The body must say `"age_confirmed": true`: the person's statement that they are at least `MINIMUM_AGE_YEARS` (18, one constant in `auth/validation.rs`); without it the answer is `422` naming that field and no account or mail is made |
| `POST /v1/auth/verify-email` | Spend the emailed token (a POST, so mail scanners that prefetch links can't burn it); signs the user in |
| `POST /v1/auth/resend-verification` | New verification link, capped per address |
| `POST /v1/auth/login` | Sign in; per-account-and-address lockout after 5 failures in 15 minutes |
| `POST /v1/auth/refresh` | Rotate the refresh token; reuse of a rotated token revokes the whole session family |
| `POST /v1/auth/logout` | End this device's session |
| `POST /v1/auth/forgot-password` / `reset-password` | Emailed single-use link; reset signs out every device |
| `GET /v1/auth/me` | The signed-in user |
| `PATCH /v1/auth/me` | Rename the account (`{"name"}`, 2 to 80 characters, trimmed). 20 an hour |
| `POST /v1/auth/change-password` | `{"current_password", "new_password"}`. The current one is asked for again, so a session someone else holds is not enough; five tries an hour per account, right or wrong. On success every session of the account ends, this one included (the cookies are cleared), every playback session it had open ends, and a notice goes to the account's address. A wrong password is `403 wrong_password` (not 401, which a client reads as a lapsed session and renews) |
| `GET /v1/me/storage` | What the account has used, may use and has left, in bytes (see *Storage quota*) |
| `GET /v1/auth/activity` | The signed-in user's last 20 security events (sign-ins, failures, resets) |
| `GET /v1/auth/providers` | The ways in this server offers: `{"google": true}` once a Google OAuth client is configured |
| `GET /v1/auth/google/start`, `GET /v1/auth/google/callback` | Sign in or sign up with Google (OpenID Connect, code flow with PKCE, state and nonce). How an account is matched, and every refusal, is in [runbooks/google-sign-in.md](runbooks/google-sign-in.md) |
| `GET /v1/auth/google/pending` / `POST /v1/auth/google/complete` | The Google sign-up waiting in this browser, and finishing it (`{"name", "age_confirmed", "role"}`, role optional) |
| `GET /v1/auth/connections` | The sign-in methods on the account |
| `POST /v1/auth/google/connect` / `DELETE /v1/auth/google` | Connect Google from Settings (the password is asked for again), or disconnect it (refused for an account Google is the only way into) |

Sessions end immediately on logout, password reset and detected token theft: each access token carries its session family, and revoking a family marks it in Redis for the token's remaining lifetime. Anything that differs between "account exists" and "doesn't" (token writes, email) runs after the response, so timing doesn't reveal accounts. Expired sessions and tokens are purged hourly.

Passwords must be 10-128 characters and are rejected if they are on a common-password list (the UK NCSC top 100k, entries of 10+ characters, embedded in the binary), trivially repetitive, or built from the account's own email.

Security-relevant events (sign-up, verification, sign-in success/failure/lockout, token theft, resets, logout) are written to `auth_events` for a year; addresses are stored only as a SHA-256. Emails go through a durable outbox (`email_outbox`): they are retried with backoff if the provider is down, a link stops being retried once it would have expired, and the body (which holds a live link) is blanked as soon as the row is sent or abandoned.

Every response carries an `x-request-id` (a caller-supplied one is kept) that is attached to all log lines for that request. Set `LOG_FORMAT=json` for structured logs.

### Storage quota

An account may keep a limited amount: `users.storage_quota_bytes` if it has one of its own (an operator sets it
by hand for now), otherwise `DEFAULT_STORAGE_QUOTA_BYTES` (25 GiB). What counts is the size of each video the
account has uploaded and still has, **as it was sent** (the original), whatever stage it has reached; deleted
and failed videos do not. It is not the size of what is stored: the encoded renditions, which come to roughly
the original again, are not counted, and the original is deleted a week after the video is ready while the
video stays counted. The limit is therefore a limit on uploads, not an invoice for storage.

An upload that would not fit is refused with `413 storage_quota_exceeded` before anything is made in storage,
and the message says what it needed and what is left. The count that decides is made inside the transaction that
adds the video, under a lock on the account's row (`for no key update`, which does not hold up anything that
only refers to the account), so uploads started at the same moment cannot all be told there is room for the
last of it. For a streaming recording, each signed part reserves its end offset under the same account
lock. The reservation only grows, so retrying a part does not charge it twice. Completion checks the
verified size under the account lock and replaces the reservation with the final size when it queues
processing. Aborting, deletion, and expired upload cleanup release the reservation. The extension keeps
its local copy when storage is full and can resume after room is made.

`GET /v1/me/storage` returns `{"storage": {"used_bytes", "quota_bytes", "remaining_bytes", "videos"}}`. The
sum includes open reservations and uses the account's usage index to find the qualifying videos.

## Video API

Creators (and admins) upload straight to object storage; the API only coordinates.

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/videos` | Declare filename, size and content type. Returns the video and presigned URLs for each part (16 MiB parts, at most 256) |
| `PUT <part url>` | Done by the browser, directly against storage. Each URL has the part's exact length signed in, so storage refuses any other size |
| `GET /v1/videos/:id/upload` | After an interruption or URL expiry: which parts storage holds, and fresh URLs for only the missing ones |
| `POST /v1/videos/:id/complete` | Verifies every part against storage (never client-supplied ETags), assembles the file and queues transcoding. Safe to retry |
| `POST /v1/videos/:id/abort` | Cancel an unfinished upload |
| `GET /v1/videos/:id` | Status (`uploading`, `processing`, `ready`, `failed`), error code, renditions. Someone else's video looks like a missing one |
| `DELETE /v1/videos/:id` | Stops serving the video at once; an hourly sweep then removes its files (waiting for any still-running transcode job to end first). Cancels an unfinished upload |

### Uploading a recording while it is being made

A file picked from disk has a size, and the part plan (and the exact length signed into each part's URL)
follows from it. A recording has none until it stops, so it has its own routes (documented in the
OpenAPI document; the other video routes are on `NOT_DESCRIBED_YET`):

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/videos/streaming` | Start with no size: `filename`, `content_type`, optional `title`, `part_size_bytes` (5 to 64 MiB, default 16), and a client-generated UUID `id`. A retry with that id and identical details returns the same open upload; changed details or a finished upload return `409 streaming_id_conflict`. The video is marked `streaming`; `upload.parts` is empty |
| `POST /v1/videos/:id/parts` | `{number, size, last}`: a URL for one more part, signed for exactly `size` bytes. Every part but the last must be exactly the part size; the last is 1 up to it. Asking again for the same part gives a fresh URL, so a lost answer or an expired URL is just asked again. `409 not_streaming` for a finished upload or one started with a size. 2000 a person an hour |
| `GET /v1/videos/:id/upload` | What storage holds, for a client that was interrupted: `uploaded` lists the numbers of the parts held in full (of exactly the part size), `parts` is empty. A shorter last part is not listed, since it is only known to be the last once the recording has ended. `409 not_uploading` once storage has assembled the file. Retry `complete` with the recording size to confirm it and queue processing if still needed |
| `POST /v1/videos/:id/complete` | Now takes `{"size_bytes": n}` for a recording (required, within `MAX_UPLOAD_BYTES`); a file's upload sends no body, and a size sent anyway must match the one it started with |

The size stated at the end gives the same part plan a file would have had. Storage is listed and every
part must be there with its planned length *before* anything is assembled (`409 upload_incomplete` names
the missing ones), and the assembled object is checked against the stated size again. So a client that
lies about the size cannot get an object of another size accepted, and a recording that stopped one part
short is refused, not published truncated. The client, which knows what it has recorded, carries on from
what `GET /v1/videos/:id/upload` says storage holds (the extension finishes an interrupted recording this way). Migration
`0027` adds `videos.streaming` and relaxes the size check for uploading streaming rows only (expand-only:
an old binary still inserts a size above zero).

### Extensions

`EXTENSION_ORIGINS` (comma separated `chrome-extension://<32 letters a-p>`, empty by default) lists the
browser extensions that may call the API as the signed-in person. An origin on the list passes the CSRF
origin check and CORS with credentials; any other extension, and any page claiming such an origin, is
`403 forbidden_origin`. A malformed entry stops the API at start instead of silently locking an
extension out. The extension itself must also be allowed to reach the API (its manifest asks for that one
address) and storage must allow its origin for the part uploads (`MINIO_API_CORS_ALLOW_ORIGIN` in
development; the bucket's CORS rule in production).

Unfinished uploads are cancelled after 24 hours. Original uploads are deleted `SOURCE_RETENTION_DAYS` (default 7) after a video is ready or has failed; only the encrypted renditions remain.

### Transcoding

`zeno-worker` claims jobs from Postgres (`FOR UPDATE SKIP LOCKED` under a lease it keeps extending; updates are fenced by attempt number so a worker that lost its lease cannot touch the job). For each video it probes the file, rejects anything unsupported, then writes AES-128 encrypted VOD HLS (ffmpeg writes it in the clear and the worker locks each segment itself, with a key that changes every 30 seconds of video; see *Revoking a viewing*): 144p, 240p, 360p, 480p and 720p (never above the source; rotation and non-square pixels handled; frame rate capped at 30), plus an audio-only rendition, with keyframes aligned every 6 seconds on every rung.

**First play, then the rest.** What people wait for is the first picture, not the whole ladder, so the work is two jobs. `transcode` encodes ONE rendition (the largest up to 360p, or the smallest there is), publishes it with a master playlist that lists only it, and in one transaction seals the key, marks the video `ready` and queues `transcode_rest`. From then on the share link plays. `transcode_rest` reads the same key back and adds the other renditions one at a time, nearest above the first one first (480p, 720p), then those below it (240p, 144p), then the audio-only one. Each is published, then added to the video's row, then to the master, in that order: a master never names a rendition that is not in storage, and never more than the row lists (playback refuses a master that does). The row's update is conditional on the key still being the one the job read, so a video encoded again (new key) is never given renditions under the old one, and a deleted video is left alone. A viewer who already holds the master keeps the ladder they were given; the next one gets the larger one. A video has one live job at a time, of either kind (a unique index), so a re-encode cannot start while the rest is still being made.

Jobs reach a worker at once: `enqueue` announces each new job with `pg_notify` (delivered when its transaction commits) and workers `LISTEN`; the poll every 2 seconds is only the fallback for an announcement that was missed and for retries that are due later. The worker runs two lanes: `WORKER_CONCURRENCY` runners for first renditions (default 1) and `WORKER_REST_CONCURRENCY` for the rest (default 1), so a long video's remaining renditions never hold up the next video's first play (they do share the machine's CPU).

Measured on a laptop (1280x720 VP9 recording, uploaded in parts like the extension does; `node scripts/first-play.mjs`): from `complete` to a link that plays 21.8 s before, **3.7 s** now for a 60-second recording (download 0.2 s, probe 0.06 s, encode 2.9 s, publish 0.08 s: 3.2 s in the worker; the other 0.4 s is picking the job up, the status check and the fetch of the playlists and the first segment) and 16.2 s for a 5-minute one; the whole ladder takes the same time as before or a little less. The encode is mostly decoding the source (decoding alone takes 1.9 s of the 2.7 s for 60 seconds), so first play grows with the length of the recording, about 3 s per minute on this machine. A recording of an hour would not play "within seconds"; encoding it in parallel pieces, or publishing segments while they are made, is the next step if that matters. The content key is stored in `video_keys`, never beside the segments, and wrapped with AES-256-GCM under `CONTENT_KEY_SECRET` (bound to the video id), so a copy of the database does not unlock the stored segments; the playlists carry a placeholder key URI that playback replaces per viewer.

Uploads are untrusted input to ffmpeg, so only an allowlist of media containers is accepted (playlists, concat scripts and other formats that reference further resources are refused before any encode); ffmpeg runs with `-protocol_whitelist file`, a scrubbed environment, a hard timeout and kill-on-cancel; output is capped at the duration limit; and metadata, chapters and subtitles are stripped. A file that cannot be processed fails for good with a short code (`unsupported_media`, `no_video_stream`, `too_long`, `resolution_too_high`); infrastructure trouble is retried with backoff.

## Recordings API

A recording is a thin row on top of a video: the entry in a person's library, whatever made it
(`upload`, `extension`, `studio`, `stream` or `meeting`). The heavy part (upload, encode, protect,
play) is the video pipeline above; recordings are the small, cheap layer people name, find and
delete. Creators and admins have a library; a recording is visible only to its owner (admins cannot
read someone else's; a moderation takedown is planned).

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/recordings` | Make one: `source` (required), `title` (default "Untitled recording", 1 to 120 characters), optional `id` (a client-chosen UUID) and optional `video_id` (one of your own). `201`, or `200` with the existing one if this `id` was already created by you |
| `GET /v1/recordings` | Your library, newest first. `limit` (1 to 50, default 20), `cursor`, `source`. Answers `{recordings, next_cursor}` |
| `GET /v1/recordings/:id` | One recording. Someone else's, a deleted one and a malformed id all answer `404` |
| `PATCH /v1/recordings/:id` | Change `title` and/or `visibility` (`private`, `link`, `public`). Needs the current `version` in `If-Match` or the body: `428` without it, `409 version_conflict` if it moved on |
| `PUT /v1/recordings/:id/video` | Give a recording its video (`{"video_id": ...}`). Repeating it is safe; a different second video is `409 video_already_attached`; a video already in another recording is `409 video_in_use`; someone else's is `404 video_not_found` |
| `DELETE /v1/recordings/:id` | Deletes the recording and, unless a course still uses it, its video. The row itself is removed for good 30 days later by the hourly sweep, with its links, view counts and link viewings (`recordings_deleted_idx` keeps the sweep to the deleted rows: 500 of them in under a millisecond on 200,000) |

A recording's `status` is read from its video, never stored: `capturing` (no video yet),
`uploading`, `processing`, `ready` or `failed`. `duration_seconds` comes from the same place.

**Creating is safe to retry.** The extension and the studio create a recording from flaky networks,
so a client sends its own random `id`. A second request with the same `id` returns the first
recording instead of making another; the same `id` with a different `source`, from another person,
or after the recording was deleted is `409 id_conflict`. Ten parallel retries make exactly one row.

**A recording follows its video.** Deleting a video deletes the recordings made of it, in the same
transaction. If a video row is removed outright (an aborted upload), the recording goes back to
`capturing`.

`visibility` is who may watch: `private` (only the owner), `link` (anyone holding one of its
share links) or `public`. Making a recording private switches every link off at once; see the
Share links API.

Writes are limited to 60 a minute per account (`recording_write`, fails closed); reading is not
limited here.

**Scale.** The library is keyset-paginated on `(created_at, id)` against the partial index
`recordings_owner_list_idx (owner_id, created_at desc, id desc) where deleted_at is null`, so a page
costs the same at any depth and never skips or repeats rows while someone scrolls. Measured on
200,000 recordings (200 owners): the first page of a library 0.15 ms, a page 500 rows in 0.18 ms,
with a source filter 0.2 ms, all index scans with no sort. Nothing is counted or cached per request,
and the status is one join on the video's primary key, so there is no stored copy to drift.

## Share links API

Anyone with a link can watch a recording, no account needed. The owner makes links (optionally
with a password and an expiry) and can revoke any of them; a visitor resolves a link to what the
page needs, then asks to play. Owner endpoints are the recording's owner's alone (admins cannot
manage someone else's links); the visitor endpoints are open to anyone holding the code.

| Endpoint | Who | Purpose |
| --- | --- | --- |
| `POST /v1/recordings/:id/links` | owner | Make a link: optional client UUID `id`, `password` (4 to 128 characters) and `expires_at` (a minute to ten years away). Repeating an id with the same details returns the same open link; a changed or closed link returns `409 link_id_conflict`. `201` includes the link and its `url`. A private recording is switched to `link` in the same transaction. At most 10 live links per recording (`409 too_many_links`) |
| `GET /v1/recordings/:id/links` | owner | The recording's links, newest first, each `active`, `expired` or `revoked`. Never carries the password hash |
| `DELETE /v1/recordings/:id/links/:link` | owner | Revoke. Ends the link's sessions at once, so no new playlist or key is given; a player that already holds them stops at the next key it needs, measured 10 to 27 seconds (see *Revoking a viewing*). Safe to repeat |
| `GET /v1/s/:code` | anyone | What the page needs: `{share: {code, requires_password, title, status, duration_seconds, expires_at}}`. A password-protected link reveals only `requires_password: true`: not even the title. Cacheable: `Cache-Control: public, max-age=15, stale-while-revalidate=45` and an `ETag` (`304` on a repeat) |
| `POST /v1/s/:code/play` | anyone | Start watching: body `{}` or `{"password": ...}`. `201` with `{playback: {session_id, playlist_url, expires_at, watermark}}`. No heartbeat and no resume point: there is no account to remember either for. `403 password_required` / `403 wrong_password`, `409 not_ready` while the video is still processing |

A code is 22 URL-safe characters (128 random bits), so a link cannot be guessed and the code is the
credential. A code of the wrong shape is `404` without touching the database; a well-formed code
that never existed is `404`; a link that was good and has closed (revoked, expired, switched off by
making the recording private, or its recording deleted) is `410 link_unavailable`, so a visitor
holding it is told it has closed. Setting the recording back to `link` brings its links back to
life, so making it private is a reversible kill switch.

**How a visitor plays.** `play` opens an ordinary playback session, tied to the link instead of an
account (`playback_sessions.share_link_id`, with a null `user_id`). The token carries the nil UUID
(`ANONYMOUS_VIEWER`), which no account can have. From there the same playlists and key server apply,
and each request asks one SQL function, `playback_access_state(user, video, link)`, whether the
session may continue: for an account it is exactly the existing course rule; for a link, the link
must be live, the recording still exist and still be shared, and still be made of this video. So
revoking a link, making the recording private, letting the link expire or deleting the recording
ends the viewing at its next playlist or key request (and revoking, going private and deleting also
end open sessions immediately). Segments already fetched keep playing, as for any viewer, but no
new key is released (see *Revoking a viewing*, below, for what that means in practice). A token for a link session does not work with a user's session, or the other
way round, or for another video.

**Passwords.** Argon2id, checked before a session starts. Each guess costs a password hash, so it
is counted first: 10 a minute per link and client address (`share_password`, fails closed), and a
spent budget refuses even the right password until the window passes.

**Limits** (per client address unless noted): `share_resolve` 300 a minute (open), `share_play` 30 a
minute (open: a Redis outage should not stop people watching what was shared with them),
`share_password` 10 a minute per link and address (closed), `share_write` 30 a minute per account
(closed). A link viewing has no concurrent-screen limit (no account to count it against); the key
server meters it per session, and the per-address limit bounds how fast sessions start.

**Scale.** A visit is one indexed lookup by code (`share_links_code_unique`) joined to the recording
and video by primary key, and the answer is edge-cacheable: with a 15 s lifetime an edge asks the
origin about a link at most about four times a minute however many people open it. A cached page
never lets anyone watch after a revoke, because playlists and keys ask the database again. Measured
on a laptop (Postgres in Docker) with 300,000 links: a lookup averages 1.2 ms from one client and
about 3,000 a second across 16; a whole visitor start (find the link, open a session, one access
check) runs about 780 a second across 16 clients with real commits, none failing. The cost per
viewing is a session row; link sessions that ended are forgotten after 7 days (account sessions
after 90). If one link's traffic ever outgrows that, the next step is stateless link tokens with
the link's status cached for a few seconds, trading instant revocation for fewer writes.

**Revoking a viewing.** Revoking closes the door at once: no new playlist, no new key. What it cannot do
is reach into a room someone is already in, so how far it reaches depends on what the player still holds.
Until Day 30 a video had one key. A player that held the playlist and that key never had to ask the API or
the key server for anything again, and fetched segments from storage, whose addresses stay valid (presigned
for the viewing, up to hours, unless `S3_PUBLIC_ENDPOINT` points at a CDN). Measured in real Chrome against
the real worker and key server (`npm run check:playback` in the first web app, `d5944c5`): a 180 second video, the link revoked 5
seconds into playing; the unmodified player carried on to the end, 176 seconds later.

Now a video's segments are locked in **periods**: every 30 seconds of video has a key of its own
(`video_keys.rotation_secs`; the key is derived from the content key with HKDF-SHA256, salted with the video
id, and the content key itself is never given to anyone: `zeno_core::segment_keys`). The playlist has a key
tag at the start of each period, naming it (`?k=<period>` on the key address), and the key server gives a
period's key only to a viewing that is still allowed, so a revoked viewer plays on only through the keys
they already hold. The key server refuses, with the same answer as for every other refusal, a period the
video does not have, a request for a rotated video with no period (so the content key cannot be asked for by
leaving `k` off), and a period for a video made before rotation. A refusal carries the web app's
`Access-Control-Allow-Origin`, otherwise the browser hides the `403` and the player retries for half a
minute before giving up (measured: that is what made the first version end 38 to 53 seconds after a revoke).

Measured the same way, with the player's own check of its link shut out so that only the keys act
(`npm run check:playback -- --api-log <file> --keys-only --wait <seconds>`; a 180 second 640x360 video, the
revoke when the video was at 6, 20 and 33 seconds): the viewing ended **24.5, 10.2 and 27.1 seconds** after
the revoke, each time at the first request for a key the player did not hold, which was refused (`403`).
Three runs on one laptop, so a range and not a guarantee; the bound is the player's read-ahead plus
the time to the next period, and a larger buffer or a longer period moves it. The web player's own check of
its link every 30 seconds (cached for 15 seconds, so almost no load on the origin) is the second line, and
whichever comes first ends the viewing.

What this does **not** do, and is not claimed to: stop someone who asks for every period's key as soon as
they have a viewing and keeps them (a tool, not a player). That takes one request per period, so it is
bounded by the per-session allowance (60, plus 7 for each period of the video: a player asks once per
period for each quality it plays) and the per-address and per-account limits (600 a minute, 5,000 a day),
and it is no different from what a viewer could have downloaded before the revoke. Segments already fetched
and decrypted by a player stay in its buffer. Videos made before Day 30 keep their one key (they are not
re-encrypted); a revoke reaches them only through the player's link check. Making keys expire by themselves
for such a tool (releasing a period's key only when the viewing has got near it) is possible and not done: it
would break seeking ahead.

**Under concurrency.** Closing a link (revoking it, making the recording private, deleting it)
ends the viewings it can see. A viewing that was starting at that moment could slip in after the
sweep and stay open on a closed link; nobody could watch through it (every playlist and key asks
again), but it would lie about being open. So starting a viewing is one statement that checks the
link and its recording and inserts the session while holding a shared lock on both rows
(`playback::repo::insert_for_link`): either the closer committed first and the visitor is told the
link is gone (`410`), or the visitor's session exists before the closer's sweep runs and is ended by
it. The cap of 10 live links is the same kind of promise: the count and the insert happen under the
recording's row lock, so 20 requests at once make exactly as many links as there is room for. The
shared lock costs about 10 to 25% of start throughput in a micro-benchmark (16 connections, real
commits: roughly 250 to 270 starts a second locked against 280 to 380 unlocked, on a laptop with
Postgres in Docker); `tests/share_chaos.rs` holds each of these races open on purpose and checks
the outcome.

**Rolling deploys.** Until every API and key-server instance runs this version, an instance that
meets an anonymous session cannot read its null user and refuses it. Roll both services out before
anyone creates a link.

## Comments and reactions

What people watching a shared recording say about it. A **comment** is words (1 to 1000 characters),
optionally pinned to a moment of the video; a **reaction** is one emoji from a fixed list of six
(👍 ❤️ 😂 🔥 👏 😮), always pinned to a moment. They belong to the recording, not to a link: revoking a link
does not take the conversation with it, and a new link shows the same one.

| Endpoint | Who | Purpose |
| --- | --- | --- |
| `GET /v1/s/:code/comments` | anyone with the link | A page, newest first (`limit` 1 to 200, default 100, and `cursor`). Never cached (`private, no-store`): it says which are the asker's. With comments turned off it is empty and says `comments_enabled: false` |
| `POST /v1/s/:code/comments` | any signed-in account | `{kind, body?, emoji?, at_ms?, id?}`. `201` with the comment. A repeated `id` with the same content returns the same comment (a retry after a lost answer); the same `id` with other content, or someone else's, is `409 comment_id_conflict`. A comment may leave `at_ms` out; a reaction may not |
| `GET /v1/recordings/:id/comments` | the owner | The same page, whether or not it is open to others |
| `DELETE /v1/comments/:id` | its author, or the owner of the recording | `204`. For anyone else it does not exist (`404`) |
| `PATCH /v1/recordings/:id` with `comments_enabled` | the owner | Closes or reopens the conversation. What was said is kept either way |

**Who sees what.** A link with no password shows its comments to anyone who has the link, signed in or
not. A link with a password shows nothing, not even this, to somebody who has not given it: they prove it
with the token of a viewing that did (the `t` of its playlist address, passed as `?t=`), and the token
is checked against the database each time (a viewing that has ended, or was of another link, proves
nothing: `403 password_required`). Only a signed-in account can leave one, so there is somebody behind
every comment; the author's name on the account is shown, never an email. Removing a comment is for its
author and the owner; to anybody else it does not exist, which would not be so if it were `403`.

**Limits** (so nobody takes over a page): leaving or removing, 10 a minute per account
(`comment_write`, fails closed); reading, 120 a minute per client address (`comment_read`, open); 200
comments per person and 2000 per recording (`409 too_many_comments`, `comments_full`). The last two
are counted before the insert, not inside it, so a burst of racing posts can pass the cap by a few.
Words are plain text: no control characters, and none of the Unicode characters that reorder the text
around them (they can make a comment read as something else on screen); joined emoji are fine. A moment
must be in the video (up to a second past its end); the length is the video's own duration.

Comments are deleted with the recording or the account that made them (`on delete cascade`): there is no
comment without somebody behind it. Not done yet: replies, editing a comment, telling the owner about a
new one (Day 40 or so, with notifications), blocking a person, reporting.

## Workspaces

A workspace is a team: people with a role each, brought in by invitation (Day 32), who can share recordings with
each other (Day 33, below).

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/workspaces` | Start one; the caller is its owner. An account owns at most five (counted under the account's own lock, so five asked for at once make five), and starts ten an hour |
| `GET /v1/workspaces` | The ones the caller is in, each with their role and how many people |
| `GET /v1/workspaces/:id` | One, with its members. Owners and admins see every address; a member sees names and their own address |
| `PATCH /v1/workspaces/:id` | Rename: owners and admins |
| `DELETE /v1/workspaces/:id` | End it for everyone, at once (soft delete; open invitations are revoked): owners only |
| `PATCH /v1/workspaces/:id/members/:user` | `{"role"}`: owners only |
| `DELETE /v1/workspaces/:id/members/:user` | Remove somebody (an owner anyone, an admin members); the caller's own id is *leaving*, allowed for anyone but the last owner |
| `POST /v1/workspaces/:id/invites` | `{"email", "role"}` (`admin` or `member`: nobody is invited as an owner). Owners invite either, admins members. Twenty an hour per account |
| `GET /v1/workspaces/:id/invites` | The invitations still waiting, never with the token: owners and admins |
| `DELETE /v1/workspaces/:id/invites/:invite` | Take one back; its link stops working at once |
| `POST /v1/invites/accept` | `{"token"}` from the link; the caller must be signed in as the account that has the address it was sent to, verified |
| `GET /v1/workspaces/:id/recordings` | The team's recordings, newest first, a page at a time (`limit`, `cursor`): anyone in the workspace |
| `PUT /v1/workspaces/:id/recordings/:recording` | Put one of the caller's own recordings in the team (moving it from another; repeating it changes nothing). `204` |
| `DELETE /v1/workspaces/:id/recordings/:recording` | Take it out (it stays in its maker's library): its maker, and the workspace's owners and admins; a member may not take out somebody else's |

**Roles** (`workspaces/permissions.rs`, plain functions with their whole table tested): an `owner` does everything
and there is always at least one; an `admin` renames, invites members, removes members and sees addresses; a
`member` works in it and sees names. Somebody who is not in a workspace gets `404` for every route that names it,
the same answer as for one that does not exist, so nobody learns a workspace exists by being refused; a member who
asks for something that is not theirs gets `403`.

**The last owner.** Counting the owners and then removing one is two statements, and two owners leaving at the same
moment would each see the other. Every change of who is in a workspace (a role, a removal, leaving, accepting an
invitation) takes a row lock on the workspace first and counts under it. Shown by test: two owners both stepping
down at once leave one owner, and with the lock taken out both succeed and the workspace has none (the test that
has both owners *leave* at once passed in that run even without the lock, so it is the step-down one that proves
the lock, not that one).

**Invitations.** An invitation is a row with a SHA-256 of a 256-bit token (the token is only in the email), valid
seven days, one open per address per workspace (a unique partial index; one nobody answered in time no longer
stands in the way of a new one). It is spent in the same transaction that adds the member, under the workspace's
lock, so one link clicked twice at once makes one member (four at once made one, in the test). Accepting needs the
account whose verified email is the invited address: with another account the answer is `403 wrong_account` and the
link is not used up; a link that is wrong, used, revoked, out of time, or for a workspace that has ended is one
answer, `400 invalid_token`. The answer to an invitation never says whether the address has an account. A
workspace holds fifty people counting its open invitations (`workspace_full`); an accepted invitation that would be
the fifty-first is refused and kept, not spent.

**Recordings in a workspace (Day 33).** A recording is still its maker's: they keep it, edit it, share it with
links and delete it. `recordings.workspace_id` (null for a personal one; set null if the workspace is ever purged)
puts it in one team, and what that gives the team is two things: the recording is in `GET .../recordings` (title,
who made it, status, length, and the video to play, but none of the maker's own controls: visibility, version,
views), and everyone in the workspace may **watch** it. Watching is one more branch in `video_access_state`, the
SQL function everything asks (starting a viewing, every playlist, every key, the sweep that ends viewings whose
reason has gone): *allowed if the person is in a live workspace that holds a live recording made of this video*.
So being taken out, leaving or being removed, the recording being deleted and the workspace ending each end a
viewing at its next request, with no code of their own; the key server asks the same function, so a player that
already holds a key is out within the 30 seconds the key lasts. The direct play route
(`POST /v1/videos/:id/play`) opens to those people through a separate check, `access::via_workspace`, and not to
every kind of entitlement: an enrolled student still plays through the lesson, not through a raw video id. Being in
a team opens exactly what is put in it: another video of the same maker's stays shut (tested).

Putting a recording in takes a *shared* row lock on the workspace and checks the person is in it under that lock;
every change of who is in a workspace takes the same row `for update`, so somebody being removed at that moment
cannot put something in. Shown by test (a removal holds the lock, the put arrives, the member is deleted, and the
put is `404` and nothing is placed). Six changes were made one at a time and a test failed every time: the shared
lock taken out, the access rule ignoring the workspace's deletion, ignoring the recording's deletion, ignoring who
is in the team, and the play check refusing every member or admitting everyone. A person who is removed
leaves what they made behind: it stays in the team, and stays theirs to change; they no longer see the team or add
to it.

**Signed-in playback is in the OpenAPI document (Day 34).** `POST /v1/videos/{id}/play` (`201` with the playlist
address, the heartbeat interval, where to resume and the watermark text; `403 playback_denied`, `404`, `409
not_ready` or `stream_limit`, `429`), `POST /v1/play/{session}/heartbeat` (`204`; `409 session_ended` is how a
viewing learns it is over, with the reason in the message) and `DELETE /v1/play/{session}`, all under a contract test
that provokes every documented status. The two playlist routes stay out of the document on purpose: they are
authorised by the token in the address and read by players, never called by a screen (they are listed as waiting,
and the list can only shrink).

**Not done.** Comments and views for members are not built (comments are for people with a link). No
limit on how many recordings a team holds. Removing a member does not end their open viewings the moment it happens,
but at their next request; a workspace is soft-deleted and nothing purges it; deleting an account while it is the only owner of a workspace
leaves a workspace with no owner (account deletion is planned: it has to hand over or end them); no notice goes to
somebody who is removed or whose role changes; no audit trail of who changed what.

## Containers

Images, the production compose file, the edge, and the database's TLS and roles are in `docs/runbooks/containers.md`. What
the code does for them: every binary stops on SIGTERM through `zeno_core::shutdown::signal` (the key server and the live
service used to listen for Ctrl-C only); a secret can be given as `NAME_FILE` instead of `NAME` (`zeno_core::config::var`
and `checked_var`: both set is refused, an unreadable file is an error that names the setting, never the path); each
binary answers `--healthcheck` for images that have no shell (`zeno_core::probe`); `api --migrate` applies the schema as the
role that owns it and exits, and `MIGRATE_ON_START=false` stops a development API from trying to migrate as a role that
may not. The API still refuses `APP_ENV=production` until a mail transport and mandatory staff second-factor exist.

## Observability

The API, the key server and the worker each serve `GET /metrics` (Prometheus text format) on **`METRICS_ADDR`**, an internal
address; unset means off, and a bad address is a startup error, not silence. The endpoint has no authentication and answers
nothing else, so it must never be published through the public proxy. The shared code is `zeno_core::metrics`.

**What is measured.** The API: every request by method, route *template* and status, with a latency histogram and requests in
flight (`http_requests_total`, `http_request_duration_seconds`, `http_requests_in_flight`); the database pool; and, sampled
from the database every 15 seconds, jobs waiting and the age of the oldest due one per kind, jobs that failed in the last hour,
unsent mail and its age, open viewings, and overdue account erasures. Counters for rate-limit refusals by policy, screen-limit
hits, and payment webhook outcomes (`ok` outcomes by name, `duplicate`, `bad_signature`, `amount_mismatch`). The key server:
key requests by status and their latency. The worker: jobs by kind and outcome (`done`, `rejected`, `transient_error`,
`encode_error`, `cancelled`, `exhausted`), their duration, and rejections by code.

**Labels are bounded by construction.** A route is its template (`/v1/workspaces/:id`), anything that matched no route is the
one word `unmatched`, a method outside the standard set is `OTHER`, and every other label is a status code or a fixed word.
Nothing a caller chooses (a path, an id, a name, an error message) is ever a label. Shown by test: two requests for different
workspace ids are one series, a made-up path leaves no trace of itself, and no UUID-shaped text appears in the output. With the
middleware made to label by the raw path the test fails.

**Alerts and a dashboard** are in `deploy/observability/` (`prometheus-alerts.yml`, `grafana/zeno-overview.json`, and an example
scrape config), each alert with an entry in `docs/runbooks/observability.md`. Tests keep them honest: every metric an alert or a
panel asks for is on the list of metrics the services emit (`observability::METRICS`; a misspelt name fails), every alert has a
runbook entry and links to it, and every entry is for a real alert.

**Not done** (also listed in the runbook): distributed tracing across the services (request ids exist in logs but are not
propagated), error tracking, the synthetic probe, alerts for disk, certificates, backups and live ingest (they need exporters or
checks that do not exist yet), business dashboards, and metrics for the `live` crate. The alert and dashboard files are checked
against the code but have not been loaded into a running Prometheus or Grafana.

## View counts

A view is counted when a share link's `play` succeeds, and it costs the visitor no database write.

| Endpoint | Who | Purpose |
| --- | --- | --- |
| `GET /v1/recordings/:id/views?days=30` | owner | `{views: {total, days: [{day, views, viewers}]}}`: all-time views, and one entry per UTC day for the last `days` (1 to 90, default 30), oldest first, zero where nobody watched. `viewers` is that day's unique viewers |
| `GET /v1/recordings/:id` and the library list | owner | carry `view_count`, the same all-time number |

**How it is counted.** `play` hands the view to a background task (`views::record`), so a counter
that is down loses that view, logs it, and never stops anyone watching. The task does one call to
Redis (`zeno_core::views`): a Lua script checks a repeat marker (`SET NX EX`, 30 minutes) and feeds a
per-recording, per-day HyperLogLog, then a `HINCRBY` adds one to a pending hash. The pending counts
are spread over 16 hashes (`recording id mod 16`) so one hot recording does not make one hot key,
and a recording and day are one field, so a million views are still one number.

**Who is "the same viewer".** A keyed hash (HMAC-SHA256 of the client's network bucket, IPv6 by /64,
and its `User-Agent`, keyed with a server secret, truncated to 128 bits). The address is never
stored and the hash cannot be checked against a guess without the secret. It is not an identity: two
people behind one address with the same browser are one viewer. Opening the same link again within
30 minutes is not a new view; unique viewers per day are a HyperLogLog estimate (about 1% off; the
test allows 2%), per day because unique counts cannot be added across days.

**The flush.** Every `VIEW_FLUSH_INTERVAL_SECS` (default 60, range 5 to 3600) and once more on
graceful shutdown, each instance goes over the 16 hashes. For each it atomically renames the pending
hash to an in-flight batch (`RENAME`, so a view lands either in the batch or in the next one, never
both and never neither), writes the batch in **one transaction**, and then deletes the in-flight
batch:

1. the batch id goes into `view_flushes` (a primary key), and if that insert finds it taken the
   batch was already written and only the Redis copy is dropped;
2. the recordings that still exist are locked in id order (`for no key update`, so two flushers
   cannot deadlock), and counts for ones that no longer exist are skipped, so a deleted recording
   never poisons a batch;
3. one upsert adds the days to `recording_views` (one row per recording per day; `views` add up, a
   day's `viewers` keeps the larger estimate), and one update adds the totals to
   `recordings.view_count`. The update leaves `version` and `updated_at` alone: a view is not an
   edit, and must not make an editor's copy stale.

If the process dies before the commit, nothing was written and the batch, still in Redis, is found
after two minutes as a stale batch and written. If it dies after the commit, the batch is found the
same way, its id is already marked, and only the leftover Redis copy is dropped. Two instances
finding the same stale batch at once write it once: the second marker insert waits for the first and
then finds it taken. So a view is counted at most once, and at least once unless Redis itself loses
the pending counts: the development Redis in `deploy/docker-compose.yml` is not configured for
persistence, so a Redis crash loses the views of the last interval, which is the price of not writing
to Postgres per view. A production Redis should run with append-only persistence
(`appendfsync everysec`), which bounds that loss to about a second. Markers are kept for 14 days,
longer than Redis keeps an unfinished batch (7).

**What it costs.** Per view: one Lua call and one `HINCRBY` in Redis. Per flush: at most 16
transactions, each touching one row per recording-day that had a view, in chunks of 1,000, however
many views that was. Measured on a laptop with Redis and Postgres in Docker: 10,000 views across 5
recordings (2,000 distinct viewers each) from 64 concurrent tasks counted in 1.3 s and flushed in
0.38 s as 5 batches writing 5 rows; every total exact, unique viewers within 2% of the true 2,000.
Counting in memory (the test double) takes 0.12 s and flushes in 0.1 s. A recording shows its new
views within one flush interval; the number is a counter for the owner, not a statement of record.

**Not done, on purpose.** Counting views on playback of an account's own videos (courses already have
progress), and per-country or per-referrer breakdowns, which would be more fields in the same
hashes. A bot farm can raise a view count by varying `User-Agent` and address; the per-address
`share_play` limit (30 a minute) bounds how fast, and nothing is paid on a count.

## Course API

Creators and admins can build courses through a versioned API. Prices are integer paise in INR; slugs are stable after creation; deleting a course is a soft delete so future enrollment and audit history are not orphaned. Updates use optimistic concurrency: send the current `version` in the JSON body or `If-Match`; a stale editor receives `409 version_conflict` instead of silently overwriting newer work.

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/courses` | Create a draft course |
| `GET /v1/courses?limit=&cursor=` | List the signed-in creator's courses using stable keyset pagination |
| `GET /v1/courses/:id` | Read an owned course; another creator's course looks missing |
| `PATCH /v1/courses/:id` | Update metadata and price with optimistic concurrency |
| `POST /v1/courses/:id/publish` | Publish only when every lesson has a ready video |
| `POST /v1/courses/:id/unpublish` | Return a published course to draft |
| `DELETE /v1/courses/:id` | Soft-delete and stop new access |
| `POST /v1/courses/:id/lessons` | Attach an owned processing/ready video; optional insertion position shifts later lessons |
| `GET /v1/courses/:id/lessons` | List dense ordered lessons, video state and computed total duration |
| `PATCH /v1/lessons/:id` | Update lesson metadata, preview flag or attached owned video |
| `DELETE /v1/lessons/:id` | Soft-delete a lesson and close the ordering gap |
| `PUT /v1/courses/:id/lessons/order` | Atomically replace the complete lesson order |
| `POST /v1/courses/:id/enroll` | Idempotently claim a published free course; paid courses point to checkout |
| `POST /v1/courses/:id/grants` | Grant an existing user access or email a pending invitation |
| `DELETE /v1/courses/:id/grants/:user` | Revoke a grant and end sessions that no longer have another access path |
| `GET /v1/courses/:id/students` | Paginated creator view of enrollment history and active state |
| `GET /v1/me/courses` | Paginated courses and entitlement state for the signed-in student |

Lesson positions are dense and all ordering mutations serialize on the course row. Reorder accepts every active lesson ID exactly once; malformed sets return `422` without changing anything, and replaying the current order is a no-op. A processing video can be arranged while encoding, but publishing requires at least one active lesson and every video to be ready. A readiness-breaking lesson mutation—or deleting a video used by an active lesson—automatically returns every affected published course to draft and bumps its version. Lesson deletion retains a tombstone for future progress and analytics history.

Free claims preserve revocation: a student removed by a creator or admin receives `409 access_revoked_by_creator` until an authorised manual grant restores access. Other revoked enrollments also cannot be reactivated through the free endpoint, and expired paid/manual entitlements cannot be converted into free claims. Revocations retain the actor, policy kind and audit history. Pending invitations are accepted by verifying the invited email; invitation emails contain a registration link without a bearer token.

## Public catalog

No account is needed to browse. These endpoints return a whitelisted projection (never a database row), only ever reach published, undeleted courses, and answer `404` identically for "hidden" and "never existed". They are cacheable: `Cache-Control: public, max-age=60, stale-while-revalidate=300` plus a content-derived `ETag` (send `If-None-Match` to get an empty `304`).

| Endpoint | Purpose |
| --- | --- |
| `GET /v1/public/courses` | Browse and search. `q` (up to 100 characters), `language`, `level`, `free=true`, `min_price`, `max_price` (paise), `sort=relevance\|newest\|price_asc\|price_desc`, `page` (1-50), `limit` (1-24, default 12). Answers `{courses, page, has_more}` |
| `GET /v1/public/courses/:slug` | The course page: description, price, creator, lesson titles and durations. A lesson carries its `lesson_id` only when it is a free preview, since that is the only one a visitor can play. No ids, versions, status or storage keys appear |
| `GET /v1/public/creators/:handle` | A creator's profile and their published courses |

Search uses Postgres full-text search with the `simple` configuration (no stemming, so mixed Hindi and English text works), ranked with title matches above short-description above long-description, plus typo tolerance on titles for queries of four or more characters. The query is parsed with `websearch_to_tsquery`, which accepts any text and never errors, so quotes, operators and SQL fragments are inert. Unknown query parameters (campaign tags on shared links) are ignored; malformed known ones are `400`/`422` with the usual error body.

A creator without a profile can still sell: the page then shows their account name and no handle.

### Creator profile and images

| Endpoint | Purpose |
| --- | --- |
| `GET /v1/me/profile` | Your profile, or `null` |
| `PUT /v1/me/profile` | Create or update: `handle`, `display_name`, `bio` (500 characters), up to five `links` (plain `https://` only). A handle is lowercase letters, digits and single hyphens (3-30), not a reserved word, unique, and **permanent** once set because shared links use it (`409 handle_locked`) |
| `PUT /v1/me/profile/avatar`, `DELETE ...` | Set or remove the picture. Needs a profile first |
| `PUT /v1/courses/:id/thumbnail`, `DELETE ...` | Set or remove a course thumbnail. Optional `If-Match: <version>`; a change bumps the course version |

Image uploads are the raw image as the body (`Content-Type: image/jpeg`, `image/png` or `image/webp`, at most 5 MB). Nothing a creator sends is stored or served as sent: the bytes are sniffed (the declared type is not believed), decoded under hard limits (4096 pixels a side, 128 MiB of memory, four decodes at once), rotated by EXIF orientation, centre-cropped, scaled down (never up) and re-encoded as a fresh JPEG, which drops all metadata and anything that was not pixels. SVG and GIF are refused. Thumbnails end up 1280 x 720 at most, avatars 512 x 512. Each upload gets an immutable key containing its content hash and a unique upload id (`images/courses/<id>/<hash>-<upload-id>.jpg`). Replaced and failed uploads are queued for cleanup after 24 hours; the worker checks database references before deleting. With `IMAGE_BASE_URL` set (a CDN in front of the bucket) image URLs are stable while referenced and cacheable; without it they are presigned links good for an hour.

## Progress

Heartbeats (every 30 s while a lesson plays) fold into per-lesson progress, kept after the playback session itself is swept, so a student's place survives. Resume now belongs to the lesson: press play again and it restarts where they were (or from the start if they were within 15 s of the end). Replacing a lesson's video resets its progress and completion; heartbeats from sessions bound to the old video cannot restore it.

| Endpoint | Purpose |
| --- | --- |
| `GET /v1/me/continue-watching` | The unfinished lesson each course was last played in, newest first (at most ten). A lesson you can no longer open (revoked, expired, video removed) is left out |
| `GET /v1/courses/:id/progress` | Every lesson of a course you are enrolled in with its progress and the course's percent complete. Anyone else, creators included, gets `404` |

The server never takes "I finished" on trust. Three numbers are kept per lesson: where the viewer is (resume follows them wherever they seek), the furthest point reached, and *credible watch time*, which grows only by forward movement the clock can account for (up to twice real time plus a few seconds, never more than two minutes per heartbeat). Dragging the slider from minute 3 to minute 55 earns a few seconds, not 52 minutes, and a burst of heartbeats cannot manufacture time. A lesson is completed when both watched time and furthest point reach 90% of its length, and stays completed. Two screens heartbeating at once take turns on a row lock, so the same seconds are never counted twice.

## Rate limits

One sliding-window limiter (`zeno_core::ratelimit`) serves every instance through a single atomic Redis script, so a budget is shared however many API servers run. Each limit is a named policy in `crates/api/src/ratelimit.rs`:

| Policy | Subject | Budget | Redis down |
| --- | --- | --- | --- |
| `public_catalog` | client address (IPv6 by /64) | 120 / minute | lets requests through |
| `play_start` | account | 20 / minute | refuses (`503`) |
| `heartbeat` | account | 30 / minute | lets requests through |
| `enroll` | account | 20 / minute | refuses (`503`) |
| `progress_read` | account | 120 / minute | lets requests through |
| `checkout` | account | 10 / minute | refuses (`503`) |
| `recording_write` | account | 60 / minute | refuses (`503`) |
| `share_resolve` | client address | 300 / minute | lets requests through |
| `share_play` | client address | 30 / minute | lets requests through |
| `comment_read` | client address | 120 / minute | lets requests through |
| `comment_write` | account | 10 / minute | refuses (`503`) |
| `share_password` | link and client address | 10 / minute | refuses (`503`) |
| `share_write` | account | 30 / minute | refuses (`503`) |
| `order_read` | account | 120 / minute | lets requests through |
| `coupon_write` | account | 30 / minute | refuses (`503`) |
| `coupon_try` | account | 20 / minute | refuses (`503`) |
| `earnings_read` | account | 120 / minute | lets requests through |
| `earnings_export` | account | 6 / minute | refuses (`503`) |
| `payout_action` | account | 10 / minute | refuses (`503`) |
| `admin_action` | account | 60 / minute | refuses (`503`) |
| `webhook_rejected` | client address, forged webhooks only | 30 / minute | lets requests through |
| `refund_request` | account | 5 / minute | refuses (`503`) |
| `refund_action` | account | 20 / minute | refuses (`503`) |

A refused request gets `429` with a `Retry-After` computed from the window (not a guess). The address is the real client: `X-Forwarded-For` is believed only as far as `TRUSTED_PROXY_HOPS` says, so a forged header buys nothing. Behind a proxy that variable must be set, or everyone shares the proxy's address and one bucket.

Authentication and upload write counters use a separate Redis counter store. Registration, login, recovery and upload creation return `503` if that store is unavailable, so their budgets cannot silently fail open.

## Payments

Money moves in two halves that never mix. An **order** is the intention to buy, made by the server at checkout; a **payment** is what the provider later tells us happened. Enrollment is granted only from a verified server-side event, never from anything the browser says (the "payment successful" callback may only make a page poll sooner).

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/checkout/:course_id` | Start or resume checkout for a paid course. No body. Returns the order and the parameters for the provider's checkout widget. `201` for a new order, `200` when the open one is returned |
| `GET /v1/orders/:id` | One order, for the person who placed it. Anyone else, the course's creator and admins included, gets `404` |

The client sends **only a course id**. Amount, currency and title are read from the database at that moment and frozen in the order (`price_snapshot`), so changing the price or the title mid-checkout changes nothing for an order already made, and there is no request field through which a price could be argued. Only INR is supported.

What checkout refuses, with the code in `error.code`: a free course (`not_payable`, use `/enroll`), a course that is not published (`course_unavailable`), your own course (`own_course`), a course you already have (`already_enrolled`), access a creator revoked (`access_revoked_by_creator`; one ended by a refund or by expiring can be bought again), and an idempotency key already used for another course (`idempotency_key_reused`).

**One open order per person per course**, enforced by a partial unique index: a double click, a second tab and twenty parallel requests all share one order and one provider order. The optional `Idempotency-Key` header (1 to 64 characters: letters, digits, `- _ . :`) makes a retry return the order the first request made, whatever has happened to it since.

**The provider can fail at the worst moment.** Creating an order is the one provider call that is never retried, because a retry after a timeout could create a second order. Instead the order id is sent as the provider's `receipt`; a request takes a database claim (60 s) before talking to the provider. The entire receipt lookup and possible create is capped at 45 s, so a slow recovery cannot outlive its claim and overlap another create. After an answer that never came, the next attempt looks the order up by receipt and adopts it. A clear refusal (connection refused, bad request) releases the claim at once; an unknown outcome (timeout, 5xx) keeps it until it lapses. The provider's answer is checked against what was asked (amount, currency, receipt) before the order is opened. Provider outages are `503`, a provider refusal is `502` without the provider's wording.

Orders live 30 minutes (`ORDER_TTL_MINUTES`, 5 to 1440). A read treats an open order past its time as `expired` immediately; starting checkout again asks the provider whether the old order was paid in its last moments (if so, `payment_processing` and no second order next to a payment in flight; if the provider cannot say, `503`), then marks it expired and makes a new one at today's price.

Provider selection is configuration, decided at startup: `PAYMENT_PROVIDER=razorpay` with `RAZORPAY_KEY_ID`, `RAZORPAY_KEY_SECRET` and `RAZORPAY_WEBHOOK_SECRET` (at least 16 characters; `RAZORPAY_WEBHOOK_SECRET_PREVIOUS` keeps the old one valid while it is being rotated), or `PAYMENT_PROVIDER=fake` for development. Production refuses the fake provider and refuses to start with no provider chosen. The Razorpay client (`zeno_core::payments`) has a 10 s total and 3 s connect timeout, retries only reads, never follows redirects (the request carries the API secret), refuses provider ids that could rewrite a URL path, and keeps credentials out of every error and `Debug` output. The fake provider can be told to fail, to fail *after* doing the work, or to answer slowly, which is how the unhappy paths above are tested without a network.

Who gets paid is settled in the plan (decision D1): Zeno's own provider account collects, and creators are paid from a ledger. Orders carry the course's creator in the snapshot so that ledger can be built from them.

### Webhooks

`POST /v1/webhooks/razorpay` is the only place a payment becomes access. It is server to server: no cookies and no account, the signature is the credential.

- **Authenticity.** The signature (`X-Razorpay-Signature`, HMAC-SHA256 of the raw body) is checked on the exact bytes received, before anything is parsed, in constant time, against the current webhook secret and, during a rotation, the previous one. A missing or wrong signature is `401` and is not recorded; only forgeries count against a per-address limit (30 a minute), so a flood of them is slowed while the provider's real traffic is never limited. Bodies are capped at 256 KiB.
- **Exactly once.** The event is recorded and handled in a single transaction. A crash or a database error rolls back everything, including the note that it arrived, and the provider's retry starts clean; a second delivery, even at the same instant, waits for the first and finds it done (`duplicate`). The event id header is not signed, so it is not the only guard: the books also key on the payment's own id, and replaying a captured body under a made-up event id still enrolls once.
- **Trust only what matches.** A payment is applied only if it belongs to one of our orders and its amount and currency equal what the order asked for. Otherwise nobody is enrolled, the answer is still `200` (so the provider stops retrying), and the event is stored with `needs_review` set. The enrollment goes to whoever owns the order, never to anyone a payload names.
- **Order of events does not matter.** `payment.captured` and `order.paid` for one payment enroll once; a late `payment.failed` never undoes a payment; a failed attempt followed by a successful one ends paid; a refund that overtakes its payment is recorded so the payment, when it arrives, grants nothing; an order that expired before the money arrived is still honoured, because the money was taken.
- **Money is never lost sight of.** A second payment for a paid order is stored with status `duplicate`, and the database allows only one `confirmed` payment per order. A payment for access a creator had blocked is recorded and does not undo the block. A payment for someone who already had the course keeps their access and links the payment. All of these set `needs_review`, listed by `webhook_events_review_idx`, and each leaves a row in `order_events`, the append-only trail of what happened to an order.
- **Refunds.** A full `refund.processed` (from us or made in the provider's dashboard) marks the payment and order refunded, ends the access that payment bought and the playback in progress. A person who is refunded may buy again and gets the same enrollment back. Partial refunds and `refund.failed` change nothing and are flagged. The receipt is queued in the same transaction as the payment and emailed after it commits.

The state changes live in `webhooks/settlement.rs` as plain functions over a connection, so reconciliation can call the same code instead of growing a second state machine.

### Refunds

| Endpoint | Who | Purpose |
| --- | --- | --- |
| `POST /v1/orders/:id/request-refund` | the buyer | Ask for the money back, with an optional `reason`. `201`; asking again returns the same request (`200`) |
| `POST /v1/orders/:id/refund` | the course's creator, or an admin | Refund the order (approving the student's request if there is one). `202`: it is with the provider |
| `POST /v1/orders/:id/refund/decline` | the course's creator, or an admin | Decline a waiting request; a `reason` is required and is emailed to the buyer |
| `GET /v1/courses/:id/refunds` | the course's creator, or an admin | The course's refunds, newest first, optionally `?status=requested` |

**The window is the one promised at purchase.** A course has `refund_window_days` (7 by default, `0` for no refunds, up to 365; set it with `PATCH /v1/courses/:id` and shown on the public course page). The value in force when the order is made is copied into the order, so changing it later changes nothing for existing buyers, and the window is counted from the moment of payment by the database's clock. A creator or admin is not bound by the window: it limits what a *student* may ask for.

**Refunds are final only when the provider says so.** Approving hands the refund to the provider with our own refund id as its idempotency key, so asking again (a retry after a timeout, the reconciliation job, two creators clicking at once) can never refund twice: one refund in flight per order is enforced by a unique index. The order stays `paid` and the buyer keeps access until the provider's confirmation arrives (as a `refund.processed` webhook, or found by reconciliation), and in that one transaction the payment and order become `refunded`, the access the payment bought ends, playback in progress is stopped, and the buyer is emailed. A refund the provider refuses is recorded as `failed` with a note, the order stays paid, and the creator may try again. Partial refunds (made, for example, in the provider's dashboard) are added up per payment and access ends when the whole amount has been returned.

Refunds made in the provider's dashboard are recorded too (origin `provider`). The amount in the ledger is what the provider actually returned, even if it differs from what we requested; a short refund leaves access active until the full payment has been returned. A webhook binds to our pending refund only by provider refund id or our receipt id, so another dashboard refund on the same payment cannot consume it. A student who has been refunded may buy again and gets their old enrollment back.

### Reconciliation

Webhooks can be lost. A job in the API process (`RECONCILE_INTERVAL_SECS`, every 5 minutes by default; safe on any number of instances at once) asks the provider about whatever has waited too long and applies the answer through the same code the webhook uses, with the event recorded as `reconcile:payment:<id>`:

- a `pending` order older than 15 minutes is checked; if it was paid, the buyer is enrolled and sent their receipt, exactly as the webhook would have done;
- an unpaid order past its time becomes `expired` (an order with a payment attempt in flight gets another hour), and an order that never reached the provider expires without asking it;
- an expired order is looked at again for 24 hours, in case a late payment's webhook never came;
- a refund the provider never answered is asked again (same idempotency key), and a pending one is checked until it finishes or fails.

Provider errors back off (a minute, doubling to an hour, with jitter); each pass claims its rows first, so two instances never work on the same order.

### Disputes

`payment.dispute.*` events are recorded against the order and flagged for review (`webhook_events.needs_review`). Nothing is revoked or refunded automatically: a dispute is a negotiation with the customer's bank, and which way it goes is a person's call. Run `select * from webhook_events where needs_review and reviewed_at is null order by received_at` to see everything waiting.

### Coupons

| Endpoint | Who | Purpose |
| --- | --- | --- |
| `POST /v1/coupons` | a creator | Make a coupon: `code`, `kind` (`percent` 1 to 100, or `flat` in paise), optional `course_id`, `valid_from`, `valid_until`, `max_redemptions`, `per_user_limit` (default 1) |
| `GET /v1/coupons` | a creator | Their own coupons, newest first |
| `PATCH /v1/coupons/:id` | its creator, or an admin | Switch off (`active: false`), move `valid_until`, raise or lower `max_redemptions` (never below what is already used). The discount itself is fixed: make a new coupon |
| `POST /v1/checkout/:course_id/preview` | a signed-in student | `{"coupon": "CODE"}` returns the price this person would pay, creating and using nothing |
| `POST /v1/checkout/:course_id` | a signed-in student | As before; the body may now carry `{"coupon": "CODE"}`. Nothing else in it is read |

**The server prices it.** The discount is computed when the order is made, in integer paise: a percent is rounded *down*, the buyer pays at least Rs 1 (the provider's minimum, so a discount that would leave less is held back to Rs 1), and a discount that covers the whole price makes the course **free**: the buyer is enrolled (source `free`) with no order and no provider call. A coupon that would change nothing is refused rather than used up. The discount, the list price and the coupon are frozen in the order, shown on `GET /v1/orders/:id`, and what the payment webhook is checked against.

**Codes** are matched case-insensitively and ignoring surrounding space (stored upper-case), and belong to the creator who made them: another creator's code does not exist for your course, and a switched-off code is "not found", so neither reveals anything. Each refusal has its own `422` code: `coupon_not_found`, `coupon_not_applicable` (made for another course), `coupon_not_started`, `coupon_expired`, `coupon_exhausted`, `coupon_limit_reached` (this person has used it), `coupon_no_effect`. Trying codes is limited to 20 a minute per account.

**Limits hold under any load.** Using a coupon is one conditional `UPDATE ... WHERE redeemed_count < max_redemptions`, which takes a row lock, so redemptions of one coupon happen one at a time: a hundred buyers racing for ten redemptions get exactly ten (the test does this). The per-person limit is checked under the same lock. An order and its redemption are made in one transaction.

**Given back when unpaid.** An order that expires without payment (found by the reconciliation job, or cleared when the buyer starts again) releases its redemption in the same statement. If the customer pays after all, the payment takes the redemption back, even past the limit: the money is in and the discount was used. Asking with a different coupon replaces the open order (after asking the provider whether it was paid, as for an expired one); the same coupon again shares it and is not a second use. A paid order keeps its redemption, and so does a refunded one, so an offer cannot be farmed by buying and refunding. A refund returns what was actually paid.

### Invoices

Off by default (`INVOICES_ENABLED`), because how Zeno must invoice (GST) is a question for a chartered accountant and decision D8 says not to guess. A plain receipt email is sent for every payment either way. With the flag on:

| Endpoint | Purpose |
| --- | --- |
| `GET /v1/orders/:id/invoice` | The invoice for the buyer's own order, as JSON |
| `GET /v1/orders/:id/invoice.pdf` | The same as a PDF download (`private, no-store`) |

- **Numbered without gaps.** `ZNO/2026-27/000001`: a prefix, the Indian financial year (April to March, by Indian time: 18:30 UTC on 31 March is already the new year), and a counter that restarts each year. The counter is advanced in the same transaction that writes the invoice and the payment's enrollment, so a number is never skipped, never reused and never spent on a sale that was rolled back. Ten simultaneous sales get ten consecutive numbers.
- **Issued with the sale.** The invoice is written in the webhook transaction (and by reconciliation, which uses the same code), and the receipt email quotes its number. An order paid before the flag was turned on is invoiced the first time the buyer asks. Duplicate payments and refunds-before-payment get none.
- **Immutable.** A database trigger refuses any `UPDATE`, `DELETE` or `TRUNCATE` on `invoices`. What is printed is copied when it is issued, so renaming the course or the buyer later changes nothing. A refunded order keeps its invoice; a credit note is not built.
- **No tax.** There is no GSTIN, no tax split and no credit note; the data has an empty `tax` slot for later.
- **The PDF** is written by a small built-in writer (`invoices/pdf.rs`) using the standard Helvetica fonts, with correct cross-reference offsets and every string escaped. Long text wraps onto additional pages instead of being cut. The standard fonts cover Latin-1 only; if the invoice contains text that they cannot display, the PDF endpoint returns `409 invoice_pdf_unsupported_text` instead of changing the buyer's name. The JSON form always has the exact text. Embedded fonts and text shaping are still needed for Unicode PDFs.

### Earnings ledger and payouts

Zeno collects every payment itself (decision D1) and takes no share, so the ledger answers one question to the paisa: *how much of the money in the provider's account belongs to whom?* It is a **double-entry book** (`crates/api/src/ledger`): every event that moves money is a *journal* whose *entries* add up to exactly zero, and the database checks that at commit, so a bug can move money between accounts but never create or lose any.

| Event | Journal | Entries |
| --- | --- | --- |
| a sale of `G` with provider fee `F` | `sale`, `gateway_fee` | customers `-G`, creator `+G`; creator `-F`, gateway_fees `+F` |
| the provider reports a fee after an estimate was posted | `gateway_fee_correction` | creator and gateway_fees exchange only the difference; the first journal remains unchanged |
| a refund of `R` | `refund` | customers `+R`, creator `-R` |
| a payout of `P` requested | `payout` | creator `-P`, payouts `+P` |
| a payout cancelled | `payout_reversal` | the reverse |
| an admin correction | `adjustment` | creator `±A`, adjustments `∓A` |

- **Written with the sale.** The sale is posted inside the webhook transaction that records the payment, grants the enrollment and issues the invoice, so a paid order without its ledger entry cannot exist: all of it commits, or none of it does (a test breaks the ledger on purpose and watches the payment roll back with it). Reconciliation posts through the same code.
- **Once per event.** A journal is unique per `(kind, source)`: the payment, the refund, the payout. A retried webhook, a reconciliation pass and a repeated request post the same thing once. A payment that is a duplicate of one already paid is never credited to the creator, and neither is a refund of one.
- **Append-only.** Database triggers refuse any `UPDATE`, `DELETE` or `TRUNCATE` on journals, entries and adjustments, refuse a journal that does not add up, and refuse entries added to a journal after the transaction that made it. A mistake is corrected by a new journal.
- **The fee** is what the provider reports for the payment (`fee`, tax on the fee included). When it does not say, or says something impossible (negative, or more than the payment), it is estimated at `GATEWAY_FEE_BPS` (default 236, about 2% plus GST on the fee) in integer paise, rounded half up. If a later verified payment event supplies the fee, one balanced correction journal replaces the estimate's effect. The creator bears the fee, including on a refunded sale: the provider does not return it.
- **Pending and available.** Money from a sale still inside the refund window promised to the buyer (frozen in the order, counted from the moment of payment by the database clock) is *pending*: a refund could still take it back, so it cannot be paid out. `available = max(0, balance - pending)`. A refund that arrives after a payout leaves the balance negative; later sales pay that debt off before anything becomes available.

| Endpoint | Who | Purpose |
| --- | --- | --- |
| `GET /v1/me/earnings` | a creator | Balance, pending, available, the smallest payout, lifetime sales, fees, refunds, adjustments and payouts (`balance = sales - fees - refunds + adjustments - paid_out`, always), and any payout waiting |
| `GET /v1/me/earnings/entries` | a creator | Their entries, newest first, paged by `cursor` |
| `GET /v1/me/earnings/export.csv` | a creator | A spreadsheet for `?from=&to=` (Indian calendar days; at most 366; default the last 90; at most 50,000 rows). Text cells that begin with `=`, `+`, `-` or `@` are defused, because a course title is chosen by a creator and an accountant opens the file |
| `GET /v1/me/payouts`, `POST /v1/me/payouts` | a creator | Their payouts; ask for one (`{"amount_paise": n}`, at least `PAYOUT_MINIMUM_PAISE`, default Rs 500, at most what is available) |
| `POST /v1/me/payouts/:id/cancel` | its creator | Withdraw an unpaid request; the money returns |
| `GET /v1/admin/payouts` | an admin | The queue, oldest request first (`?status=`) |
| `POST /v1/admin/payouts/:id/pay` | an admin | Record that the transfer was made: `{"method": "bank_transfer"|"upi"|"other", "reference": "UTR..."}`. The creator is emailed |
| `POST /v1/admin/payouts/:id/cancel` | an admin | Decline, with a required reason; the money returns and the creator is told why |
| `POST /v1/admin/ledger/adjustments` | an admin | `{creator_id, amount_paise (signed), reason}` for what the automatic postings cannot cover (a chargeback lost, a goodwill credit) |
| `GET /v1/admin/ledger/integrity`, `POST /v1/admin/ledger/backfill` | an admin | Run the check now; post the sales and refunds that predate the ledger (safe to repeat) |

**Payouts are reserved first.** A request moves the money out of the creator's balance in the same transaction that records it, under a lock on the creator, so however many requests race, no more is reserved than there was (twenty at once: one wins). A creator has one open request at a time. An admin then makes the bank transfer by hand and records how and the bank's reference; paying and cancelling at the same instant have exactly one winner.

**The nightly check** (`ledger/integrity.rs`, also on demand) compares the book with everything else and should always come back empty: every journal balances, every payment that paid an order has its sale, the amount and the reported fee agree with the payment, what each creator is owed for an order equals payment minus fee minus succeeded refunds *as read from the payments and refunds tables*, every refund, payout and adjustment is in the book and the book has nothing they do not explain. Any finding is logged as an `ledger_integrity` alert.

### Breaking it on purpose

Three things try to get around the payment path from the outside, and a mutation pass checks that they would notice if a guard were removed.

- **Negative suite** (`tests/payments_negative.rs`): forged, replayed and malformed webhooks (any content type, an empty or absurdly nested body, event ids that look like SQL), a price named by the client, a cross-site checkout, an idempotency key used by someone else, coupon codes made of wildcards and injection, a refund for a payment we never saw, one that arrives before its payment and does not match it, and a second payment for a refunded order.
- **Chaos suite** (`tests/payments_chaos.rs`): the connection killed at each write a payment makes (nothing survives half-way); requests abandoned at every instant of their life (all or nothing); a database that keeps dropping every connection while payments pour in, through a pool configured as production's is (each payment still lands once, with its provider fee); and a seeded soak of sixteen orders, each with its own fate (paid, refunded, partly refunded, failed first, failed late, never paid, paid with no webhook, wrong amount), arriving in any order, twice or three times, alongside reconciliation and a failing database, checked against a model of what each order must end as and against the ledger's own integrity check.
- **A payment cannot be refunded for more than it was.** The handler checks before it records (an event that says otherwise is flagged `refund_exceeds_payment` and changes nothing), a database trigger refuses such a row, and the nightly check reports it. The negative suite found this: a signed refund of a hundred times the payment used to charge the creator all of it. A *different* refund of a payment already returned in full is flagged the same way, not quietly filed.
- **Mutation pass.** Forty-five deliberate breakages of the code in `payments/` and `webhooks/` (a signature check removed, an amount compared loosely, a refund cap off by a paisa, a lock taken out...): a test notices every one, apart from two that change nothing anyone can observe (a guard the SQL repeats, and a status no code writes). Eleven were not noticed at first; each became a test or, once, a fix.

## Authorization matrix

`crates/api/tests/authz_matrix.rs` calls every route as an anonymous visitor, an enrolled student, a student who is not enrolled, the owning creator, another creator and an admin, each time against freshly created resources, and compares the status with a declared policy. A second test reads the router source and fails if any `.route(...)` is missing from the table, or the table lists a route that no longer exists. A new endpoint therefore cannot ship without someone deciding who may call it.

## Playback

| Endpoint | Purpose |
| --- | --- |
| `POST /v1/videos/:id/play` | Start a playback session. Returns the master playlist URL (carrying a signed token), where to resume, the heartbeat interval and the watermark text |
| `GET /v1/play/:session/master.m3u8?t=` | The master playlist, rewritten for this viewer. Authorised by the token alone (players send no cookies) |
| `GET /v1/play/:session/:rendition.m3u8?t=` | A rendition's playlist: segments become presigned storage URLs valid for the session, the key URI points at the key server |
| `POST /v1/play/:session/heartbeat` | Every 30 s with `{"position_seconds": n}`: keeps the session alive and saves the position for resume |
| `POST /v1/play/:session/events` | Record a batch of playback measurements using the playlist token in the JSON body. Also works for shared viewings |
| `DELETE /v1/play/:session` | Stop watching and free the screen |
| `GET /v1/keys/:video_id?t=` | `zeno-keyserver`: the 16-byte AES key, `no-store` |

A viewer with no account can also watch through a share link (`POST /v1/s/:code/play`, see the
Share links API): their session is tied to the link instead of a user, and `playback_access_state`
answers for it; everything below about tokens, playlists and the key server applies to both.

Who may watch is decided by one database access rule. Creators and admins may preview their videos directly through `POST /v1/videos/:id/play`; students start through `POST /v1/lessons/:id/play` and need either a published free-preview lesson or an active enrollment (`not revoked` and `not expired`) in any course containing that video. Existing enrollments keep working while a creator temporarily unpublishes to edit, and for 30 days after a course is soft-deleted; new claims require a published course. Raw video IDs never act as a student access API.

The playback token (HMAC-SHA256, `PLAYBACK_TOKEN_SECRET`, shared by API and key server) names one session, video and user and expires with the session (twice the video's length plus an hour, between 2 and 12 hours). A token is never enough on its own: every playlist, heartbeat and key request re-checks both the open session and the current entitlement. Revocation ends inaccessible sessions with `access_revoked`; expiration ends them with `expired`; another valid course or free-preview path keeps the shared video playable.

Sign-up is limited to `REGISTER_LIMIT_PER_HOUR` accounts an hour from one network (default 10; only the browser e2e suite, which
signs up many accounts from one address, raises it). An account may have `MAX_CONCURRENT_STREAMS` (default 2) sessions open. A screen silent for 3 minutes gives up its slot to the next one to press play and is told why when it returns; simultaneous presses are serialised per account, so the limit can't be overshot. The key server only answers browser requests from the web app's origin (a key URL pasted into a player on another site is refused), caps key fetches per session, and applies Redis-backed per-address and per-user limits before releasing a key (600 a minute per address and 5,000 a day per account by default: a video asks for a key about twice a minute for each quality it plays, so a classroom behind one address needs far more than it did when a video had one key). It fails closed if that limiter is unavailable. The content key is unwrapped only at that moment. Stored playlists are rewritten strictly: an unknown rendition, a foreign URI, a segment name with a path in it or a playlist without encryption is refused rather than passed on.

Playback and key responses are private, `no-store`, and carry `Referrer-Policy: no-referrer`; request tracing records paths but never query strings, so playback tokens are not written to application logs. For zero-downtime secret rotation, configure the versioned `PLAYBACK_TOKEN_SECRETS` and `CONTENT_KEY_SECRETS` keyrings documented in `.env.example`: new material uses the active version while retained versions continue to verify/open existing sessions and videos.

### Segment delivery

The playlist rewriter asks a `SegmentSigner` (`zeno_core::delivery`) for each segment's address. Without a CDN that is a
presigned link to the private bucket, as before. With `CDN_BASE_URL` and `CDN_TOKEN_SECRET` set (both or neither; a
non-https address is refused in production) it is an address on the CDN host:

```
{CDN_BASE_URL}/{object key}?exp={unix seconds}&sig={base64url(HMAC-SHA256(secret, "{path}
{exp}"))}
```

The signature covers the path and the expiry, so a token works for one segment only and cannot be extended by hand. The
viewer's own playback token never goes to the CDN, and keys never go through it (they still come from the key server).
`CdnSigner::verify` is the reference check for an edge: signature first (constant time), then expiry with
`CDN_TOKEN_SLACK_SECS` of slack for clock skew, so a forged expiry cannot be told apart from a forged signature.

Rules for whatever sits at the edge: cache on the **path only**, never the query (or every viewer misses); cache
segments for a long time (they never change), and never the playlists (they are rewritten per viewer by the API, with
`no-store`); do not log query strings (the token is a bearer secret for a few minutes); keep the bucket private so
that only the CDN can read it. **Not built:** no real CDN is wired up (the choice, D2, is open and each CDN has its own
token format, so `verify` is a reference, not an adapter), no purge on video deletion, no hotlink or IP binding, and no
cache-hit measurement. Day 45's staging, DNS and negative tests against a real CDN remain.

### Secret rotation

`key-rotation` is a worker package binary. Its `status` command counts wrapped keys by version,
`rewrap [batch-size]` authenticates and updates older envelopes in restartable transactions, and
`retire <version>` records the database fence once zero wrappers still use that version.
Re-wrapping preserves each video's content key and segment periods. The worker verifies the
content key when publishing renditions, so changing its envelope alone leaves the job valid.

Access JWTs use `JWT_ACCESS_SECRETS` and `JWT_ACCESS_ACTIVE` during rotation. Retained keys
also verify legacy cookies, and the refresh session works across signing-key changes. The
content, playback, and JWT keyrings can be projected from a secret manager using their
`*_SECRETS_FILE` settings. The API and worker switch storage signing credentials through
`S3_CREDENTIAL_SLOT`, with both credentials kept active at the provider through the presigned
URL lifetime. The local operator runbook covers rollout, retirement, backups, and rollback.

The watermark (`name · phone or email · session code`) is for the player to draw over the video and keep moving; it is what makes a screen recording traceable to an account and a session.

### Playback measurements

The web players send `{token, events: [{seq, kind, value?}]}` about every 15 seconds and flush on
`pagehide` using a same-origin beacon. The API accepts up to 24 events and 8 KiB per batch, at most
12 batches per minute per session. Event kinds cover player starts, first frames, rebuffering,
quality, errors, seeks, watch time and endings. Values are bounded numbers: milliseconds for times,
vertical pixels for quality, seconds for seek and categories 1–4 for authorization, network, media
and startup errors. The payload carries no user-supplied text or browser identifiers.

The playback token must match a session with current viewing access. Telemetry leaves playback
liveness alone. A final beacon can arrive up to 30 seconds after an explicit stop while access
remains valid. The API ignores repeated sequence numbers even across UTC midnight and bounds
accepted watch time to twice server-measured session time. This is a plausibility ceiling for
client observations. PostgreSQL partitions by the session's UTC start day, timestamps each event
on receipt. The hourly sweep creates seven future buckets and drops old ones. It retains 91 UTC
buckets so the oldest of the 90 IST report days can be rebuilt for sessions crossing midnight.
Ship migrations before the API and web app.

## Analytics

| Endpoint | Access | Report |
| --- | --- | --- |
| `GET /v1/analytics/courses/:id` | Owning creator | Course totals, daily revenue, enrollments and refunds, plus per-lesson views, unique viewers, watch time, completions and retention |
| `GET /v1/admin/analytics/playback` | Admin | Time to first frame at p50/p95 and the ratio of buffering time to buffering plus watched time |

Both accept inclusive `from` and `to` in `YYYY-MM-DD`, default to the latest 30 IST dates, and
serve up to 90 IST dates. Responses are private. `refreshed_at` is null until the first rollup
commits. The job runs on startup and hourly, replaces the latest three days, and catches up from
the last successful day after downtime. All rows in a report come from one database snapshot.
To rebuild the retained history from source data, run `cargo run -p zeno-api -- --rebuild-analytics`
against the migrated database. Another refresh holding the advisory lock causes the command to exit.

A lesson view means an authenticated lesson playback session started. Watch time and the 100
retention buckets come from consecutive positions on the same screen, bounded by elapsed server
time. A new screen's first position and large seek jumps earn zero watch time. Completions follow
the existing progress rule. Uniques are deduplicated across the whole requested date range, and
soft-deleted lessons appear while the range includes their history. Drop-off timestamps use the
current video's duration, so they are approximate if the lesson's video was replaced. Lesson
measurements begin with migration 0036. Historical orders and enrollments are included if they
fall in the requested range. Revenue is paid order value in INR paise. Refund totals count
succeeded refunds for charges that funded a sale. Enrollments count first enrollments.

Reports contain aggregate counts. The admin report suppresses metrics for fewer than five
measured viewers. Signed-in viewers are deduplicated across sessions and anonymous viewers are
counted by session. Each session contributes its first measured frame once within the range.

### Student management

| Endpoint | Purpose |
| --- | --- |
| `GET /v1/courses/:id/students` | Course roster with cursor pagination, `q` for literal name/email/phone search, and `watching=true` for current viewers |
| `GET /v1/courses/:id/students.csv` | Stream a snapshot of the filtered roster across all pages as a private attachment |
| `PATCH /v1/courses/:id/students/:user` | Extend a finite expiry with `{"expires_at": "<RFC 3339>"}` and record the action |
| `POST /v1/courses/:id/students/:user/end-sessions` | End that student's open lesson sessions for this course and return the number ended |
| `DELETE /v1/courses/:id/grants/:user` | Revoke enrollment access with an optional `reason` |

The roster and mutations follow the existing owner/admin policy. Progress counts completed current
video lessons. Last seen is the student's latest lesson progress or stream activity for the course.
`watching_now` counts distinct enrolled viewers with a valid stream in the playback idle window.
Active devices count distinct active login families, with a per-stream fallback for playback
created before migration 0037. The API exposes counts and timestamps without device identifiers.

Extensions preserve the entitlement source and payment reference. They may renew an expired
enrollment, and reject attempts to shorten, cap an indefinite enrollment or revive a revoked one.
Ending a session leaves enrollment access intact and stops only streams started through the
course's lessons, including when courses share a video. The CSV uses a consistent read snapshot
and escapes spreadsheet formula prefixes.

Phone OTP sign-in, 2FA, CAPTCHA and a production mail transport are planned.

## Admin console

The console API lives under `/v1/admin`. Admins can manage account restrictions, sign-outs,
verification, video takedowns, failed transcodes and feature flags. Support can search accounts
and inspect operational summaries. Signup accepts only student and creator roles. Provision
staff roles through a controlled operator process. **Mandatory staff 2FA is a production launch
blocker.** The API also requires a production mail transport before launch.

Account restrictions revoke refresh credentials and end playback in one transaction. Signed API
requests confirm the current account role and session in Postgres. The Redis marker rejects a
revoked family quickly. Restriction hides the creator's courses from fresh catalogue results and
blocks new checkout and free enrollment. Restoring an account leaves old sessions revoked.

A read-only account view is scoped to the operator's login family and expires after ten minutes.
It presents a masked account summary and bounded course and enrollment information under the
operator's own authenticated identity. Opening and closing are audited. Staff cannot use the
account management actions on staff accounts.

Admin-only actions require a reason. The append-only audit table records the actor, action,
target and reason. Orders open with payment and webhook summaries. Revealing a specific raw
payload is an audited administrator action. Webhook review lists events marked for review.
Retrying an eligible failed transcode enqueues a new job and preserves the history of the failed
attempt.

## Request rate limits

Every matched API route has a per-network backstop. Reads allow 3,000 requests per minute and
writes allow 1,200, per method and registered route template. Upload-part signing allows 12,000
per minute on a shared network alongside its tighter per-account budget. Path IDs and query values share
the route's bucket. GET and HEAD share a budget, IPv6 uses a /64, and IPv4-mapped IPv6 addresses
use their native IPv4 bucket. The backstop fails open during a counter-store outage so that
shared networks and outages do not take the API offline. Existing account, session, and other
tighter handler budgets still apply, including their own fail modes. Liveness, readiness and
CORS preflight are exempt. Refusals include a `Retry-After` header.

The key server keeps its address, viewer and playback-session budgets. A request for an invalid
period or for an exhausted session does not extend liveness or spend another session fetch.
An exhausted session returns `Retry-After` based on that session's expiry. Repeated signed
requests that name another video emit a structured signal on the fifth mismatch in a minute.

### Playback sharing signals

The console checks the current and previous IST dates. For each date it counts distinct
networks and sign-in families and looks for repeated playback starts at the concurrent-stream
limit. The score is the higher of the two daily scores, on a 0–100 scale. Network churn by
itself adds at most 10 points. A sign-in family is an estimate of a device.

Operators may populate `playback_network_metadata` with local CIDR-to-ASN data and geolocation
estimates with an accuracy radius. The longest matching prefix is used. Travel comparisons
subtract both accuracy radii and ignore rows marked as proxies. Without imported data, network,
device, and concurrency signals still work. The service sends no addresses to an external
lookup provider.

Creators get a score calculated from lesson starts in their own course. Administrators get
the account-level score. Both APIs return only the score. The CSV and the support account
view omit it. Scores are for human review and take no automatic action.
## Privacy settings and exports

Signed-in accounts review the current notices and save separate playback analytics and
marketing choices in Settings. An explicit playback analytics opt-out suppresses future
signed-in playback quality events. Playback access, progress and security processing continue.
Accounts with unset choices and anonymous viewers retain the existing telemetry behavior.

The API queues one personal data export per account. A polling task claims its row, writes an
allowlisted JSON snapshot to private object storage and queues a link to Settings by email.
Download requires a signed-in request from the same account. The URL lasts at most five minutes.
The archive expires seven days after the request and is removed by a retryable storage sweep.
Allow `private/exports/` only through authenticated storage requests. CDN deployments must
forward the full signature and honor the private cache directive. Storage deployments with
versioning must also expire historical archive versions.

### Retention schedule

How long personal data is kept. The periods are constants in `privacy/retention.rs`, the cleanup jobs use those
constants, and a test fails if this table and the code disagree. Rows marked *deployment* are enforced by how the
service is run, not by this code; the operator must set them to match.

| Data | Kept | Counted from | Enforced by |
| --- | --- | --- | --- |
| Sign-in and security events | 365 days | the event | `auth::repo::purge_expired` |
| Expired sign-in sessions | 7 days | expiry | `auth::repo::purge_expired` |
| Revoked sign-in sessions | 1 day | revocation | `auth::repo::purge_expired` |
| One-time tokens | 1 day | expiry or use | `auth::repo::purge_expired` |
| Outbox rows (body blanked at send) | 7 days | send or failure | `auth::repo::purge_expired` |
| Ended playback sessions | 90 days | the end | `playback::repo::sweep` |
| Share-link viewings | 7 days | the end | `playback::repo::sweep` |
| Raw playback events | 90 days | their UTC day | `playback::events::maintain_partitions` |
| Deleted recordings | 30 days | deletion | `recordings::service::purge_deleted` |
| Personal data exports | 7 days | the request | `privacy::exports` |
| Account deletion grace | 14 days | confirmation | `privacy::erasure` |
| Application logs | 30 days | the entry | deployment |
| Backups | 35 days | the backup | deployment |

A deleted account can still appear in a backup until that backup expires (35 days). A restore from backup must replay
completed erasures before the service takes traffic (`docs/runbooks/backups.md`). The backup job enforces the 35 days for
the copies it writes; copies kept elsewhere must expire the same way.

### Account deletion

Settings asks for the current password, then emails a one-hour token to the verified address.
Confirming while signed into that account schedules erasure after 14 days. Cancellation is
available during grace. The worker checks obligations again at execution and delays requests
with active coursework, workspace ownership, unresolved payments, media processing or a hold.

Erasure disables the account, scrubs identifying fields, removes personal activity and detaches
retained analytics from the account. Financial identifiers continue to reference a disabled
tombstone. A durable storage inventory removes originals, rendition prefixes, owned images
and exports, and retries failed deletions. Completion is recorded after the inventory is empty.
Versioned storage, public CDN invalidation, backup expiry and financial retention remain
deployment controls. Keep backups and logs on a reviewed retention schedule.
