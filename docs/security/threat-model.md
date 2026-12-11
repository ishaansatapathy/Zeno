# Threat model

What could go wrong at each part of Zeno, what stops it today, and where the evidence is. It follows STRIDE (spoofing,
tampering, repudiation, information disclosure, denial of service, elevation of privilege), but only the threats that
matter for that part are listed, not a cell for every letter.

Read the **Evidence** column as the honest bit: a test name means the behaviour is checked on every push; "read, not
tested" means I saw the code do it and no test fails if it stops; "none" means nothing does it. The companion pages are
`review-findings.md` (what the review found and fixed) and `negative-suite.md` (the refusals that are tested).

## What is being protected

1. **Paid video.** A person who has not paid, or whose access ended, must not be able to watch. Encrypted segments (AES-128
   HLS) with a per-video content key that is itself sealed in the database.
2. **Money records.** Orders, payments, refunds and the ledger must be right and must not be forgeable by a buyer.
3. **People's data.** Accounts, emails, what they watched, who they are to a creator.
4. **The creator's source files** and the platform's availability.

**Out of scope, by design:** a person who is *allowed* to watch can still record their screen, or take the key and the
segments they were handed. AES-128 with a key server limits and ends access; it is not DRM (Stage 2 in the plan). A
watermark deters, it does not prevent.

## Trust boundaries

Browser or extension → edge (Caddy) → web app and API → key server, worker, database, Redis → object storage and the CDN →
the payment provider's servers calling back. Everything on the left of the edge is untrusted. Uploaded files are untrusted
all the way down to ffmpeg.

## Per component

### Browser and web app

| Threat | Control | Evidence |
| --- | --- | --- |
| A hostile site frames a Zeno page and tricks a click (clickjacking) | `frame-ancestors 'none'` and `X-Frame-Options: DENY` on every route | `web/lib/headers.test.ts`, smoke test through the edge |
| A sign-in link sends the person to another site (`?next=`) | only same-site paths are followed | `web/lib/next-path.test.ts` |
| Script injected through text a user wrote (course titles, names, comments) | React escaping; no raw-HTML sinks in `web/app`, `web/components`, `web/lib` | a search for sinks, not a full review; **no CSP for scripts** |
| A one-time link leaks in the `Referer` header | `Referrer-Policy: no-referrer` and `no-store` on token pages and share links | read in `next.config.mjs`, not tested |
| A cross-site page makes the browser send a state-changing request | origin and `Sec-Fetch-Site` checks in the API | `cross_origin_state_changing_requests_are_blocked`, `browsers_that_declare_a_cross_site_request_are_blocked_even_without_origin` |
| Another site reads API responses | CORS allows only the web app's origin | `cors_allows_only_the_web_app_origin_with_credentials` |

### Browser extension

Acts as the signed-in person, so it is a way in. `only_extensions_on_the_list_may_act_as_the_signed_in_person` (API) says
only listed extension origins are accepted. Its recording bubble frames only its own page. Not reviewed beyond that.

### Edge (Caddy)

| Threat | Control | Evidence |
| --- | --- | --- |
| Metrics, readiness or internal ports reachable from outside | only Caddy publishes ports; `/metrics` and `/ready` are not routed | smoke test |
| Huge or slow requests | body-size limit at the edge, slow-client timeouts | smoke test (oversized webhook is refused at the edge) |
| Downgrade to HTTP, MIME sniffing | HSTS, `nosniff`, no `Server` header | smoke test |

### API

| Threat | Control | Evidence |
| --- | --- | --- |
| Password guessing | five failures lock even the right password; a stranger cannot lock the owner out; a forged forwarded address cannot dodge it | `five_failures_lock_further_attempts_even_with_the_right_password`, `a_stranger_cannot_lock_the_owner_out_from_another_address`, `a_forged_forwarded_for_prefix_cannot_dodge_the_lockout` |
| Stolen refresh token | reuse detection ends the family and its access tokens | `token_theft_detection_also_cuts_off_the_thiefs_access_token` |
| A logged-out or reset session keeps working | revocation checked in the database and a Redis marker | `logout_kills_the_access_token_immediately_not_after_fifteen_minutes`, `resetting_the_password_cuts_off_every_devices_access_token` |
| Reading or changing another person's data (IDOR) | role and ownership checks | `authz_matrix` (in-process, not against a running stack) |
| Forged payment webhook, replay, wrong amount | HMAC over the exact bytes, event-id and body idempotency, amount and currency checks | `anything_not_signed_by_the_provider_changes_nothing`, `the_same_event_delivered_again_changes_nothing`, `a_payment_for_a_different_amount_enrolls_nobody_and_is_flagged` |
| Client names its own price | the price is read from the course, never the request | `a_price_the_client_names_is_never_used` |
| Account enumeration | same answer and no waiting on mail for unknown addresses | `unknown_addresses_get_the_same_answer_and_no_mail`, `responses_never_wait_for_email_so_timing_cannot_reveal_accounts` |
| Internals in error messages | JSON errors with request ids, no detail | `errors_are_json_and_never_leak_internals`, `internal_failure_detail_never_reaches_the_status_response` |
| A flood | per-route ingress budget, rate limits by policy | `ingress_budget_follows_the_route_template_across_ids_and_head`, `ratelimit` tests |
| Staff abuse | audit log of security events | `audit_log` tests. **Staff second factor is not built**, and the API refuses `APP_ENV=production` until it is |

### Key server

The most sensitive hot path: it hands out the content key.

| Threat | Control | Evidence |
| --- | --- | --- |
| Key without a valid session | token and open session both required | `forged_expired_and_malformed_tokens_are_refused`, `ending_the_session_or_deleting_the_video_stops_key_delivery_at_once` |
| A token for one video or session used for another | the token names both and they are checked | `a_token_only_opens_the_video_and_session_it_was_issued_for`, `a_token_must_describe_the_session_it_names` |
| Access ended (refund, revoked enrolment, reset) | rechecked on each fetch | `key_delivery_rechecks_student_enrollment_and_ends_revoked_sessions`, `a_refund_ends_playback_that_is_in_progress` |
| A page on another site fetches the key | `Origin` check | `a_page_on_another_site_cannot_fetch_the_key_even_with_a_good_token` |
| Scraping keys in a loop | per-session budget, per-IP and per-user limits | `a_session_that_keeps_fetching_the_key_is_cut_off`, `ip_and_user_rate_limits_return_retry_after` |
| The key cached by a proxy or CDN | `no-store` | `a_valid_request_gets_the_videos_key_and_nothing_may_cache_it` |
| Wrapped key opened under the wrong secret | an error, never a key | `a_key_sealed_under_another_secret_is_an_error_not_a_leak` |
| A request with **no** `Origin` | allowed on purpose, for native players; the token alone decides | `keys.rs`. This is the weakest assumption on the page: it relies on the token and the budget, not on the browser |

### Worker (ffmpeg on untrusted files)

| Threat | Control | Evidence |
| --- | --- | --- |
| A container that makes ffmpeg open other files or URLs (playlists, concat, network inputs) | allow-list of container formats, checked from ffprobe before any encode | `containers_that_can_reference_other_resources_are_refused` |
| Decompression or size bombs | limits on dimensions, duration, stream count, source bytes | `limits_on_duration_and_resolution_are_enforced`, `absurd_stream_counts_and_empty_dimensions_are_refused` |
| A declared pixel shape that inflates the output | displayed width must be finite and within the limit | `a_declared_pixel_shape_cannot_inflate_the_output` (fixed 12 Dec) |
| Metadata leaking from the source into outputs | `-map_metadata -1`, chapters and data streams dropped | read, not tested |
| A file with no readable duration | allowed; time and size are bounded elsewhere | `a_missing_duration_falls_back_to_streams_and_is_otherwise_tolerated`. **Not re-verified** that something else bounds an endless stream |
| Compromised ffmpeg process | non-root image, read-only root, all capabilities dropped | smoke test. Worker image is Debian with libx264 (GPL), larger than the distroless ones |
| Hostile real files | none tried: only generated probe output | **no corpus of malformed media; no fuzzing** |

### Playlist rewriter (API)

Stored playlists are rewritten per viewer. A tampered object in storage must not turn the API into a proxy or serve
video in the clear. Everything unexpected is refused, including (since 12 Dec) lines with control or line-break
characters. Evidence: `a_media_playlist_is_refused_or_made_only_of_our_own_addresses`,
`a_master_playlist_is_refused_or_points_only_at_our_renditions` (30 000 generated playlists), `a_tampered_stored_playlist_is_never_passed_on`.

### Tokens

Playback token: HMAC-SHA256 with domain separation, fixed binary layout, signature checked before content, one spelling
per token (`exactly_one_string_verifies_for_a_token`). CDN token: HMAC over path and expiry, constant-time check, slack for
clock skew, one spelling (`a_token_has_one_spelling`). Not done: a token is bearer-only; IP binding is off by design
(mobile networks switch).

### Database, secrets and keys

| Threat | Control | Evidence |
| --- | --- | --- |
| The app role changes the schema | separate migrator and app roles | smoke test (create and drop refused) |
| Plain-text database traffic | `hostssl` only, `verify-full` against a private CA | smoke test |
| Stored content keys read from a dump | wrapped under a secret that is not in the database, bound to the video id | `key-rotation verify`, `rotation` tests |
| Lost content-key secret | **every video is unplayable.** Escrow is a written procedure | `backups.md`; nothing verifies it was done |
| Money records altered | immutable ledger, integrity check, database refuses double payment and over-refund | `the_database_itself_refuses_two_confirmed_payments_for_one_order`, `the_database_itself_refuses_refunds_past_the_payment`, `api --check-integrity` |
| Secrets in the repository | history scanned in CI | `secrets` job (12 Dec): 472 commits, no real secret |
| A known-vulnerable dependency or image package | `cargo audit`, `cargo deny`, Trivy; one dated ignore each for the two distroless findings | CI |

### Backups

Encrypted with `age` to a key kept off the host; a restore into an empty database is rehearsed in CI; the drill opens
every wrapped key. **Not covered:** nothing copies backups off the host, no point-in-time recovery, no alert for a missing
backup, an erasure after the last dump is not replayed unless the old database survives. See `backups.md`.

### Object storage and CDN

| Threat | Control | Evidence |
| --- | --- | --- |
| Segments fetched without a grant | short-lived presigned URLs, or a CDN token | `with_a_cdn_segments_come_from_the_cdn_with_a_token_and_keys_never_do` |
| Keys served through the CDN | never: keys come from the key server only | the same test |
| The bucket readable by anyone | **not verified.** There is no real bucket or CDN yet; "only the CDN may read" is a setting to make and check on staging | none |
| Segments in the clear | encryption is enforced by the rewriter (no key, no playlist) | `rewrite_media` refuses playlists without a key |

### Payment provider

The provider's callbacks are untrusted until the signature checks. Reconciliation asks the provider about orders the
database knows, which covers lost webhooks, not orders the database never recorded (for example after a restore, see
`backups.md`). Live keys and their rotation are an operator task.

### Live (`crates/live`)

A stub: `check_stream_key` returns 501. **Nothing here is protected because nothing exists.** The stream-key, second
publisher, window and enrolment checks in the plan are future work and need tests when the service is built.

## The largest open risks, in order

1. **No Content-Security-Policy for scripts**, so any future injection bug becomes script execution. Framing is blocked; the rest is not.
2. **No fuzzing and no hostile media corpus** for ffmpeg input. The probe and the rewriter are tested with generated input only.
3. **Escrow of the content-key secret and the backup key is unverified.** One lost secret loses every video.
4. **Staff second factor is not built** (the API refuses production until it is), and the staging checks do not exist.
5. **The object store and CDN access rules are unverified**, because neither is real yet.
6. **The key server accepts a request with no `Origin`**, relying on the token and the fetch budget.
