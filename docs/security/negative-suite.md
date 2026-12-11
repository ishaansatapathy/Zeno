# The negative security suite

What must keep being refused, and which test says so. Run all of it with `scripts/negative-suite.sh` (10 test binaries,
165 tests, all passing on 11 Dec 2026). CI already runs them as part of the `rust` job, so every push checks them; this page
makes the list explicit, so a gap is visible instead of assumed. A new security bug fix adds its test to one of these
files and, if it opens a new area, to this page.

The mapping below is by test name and what I read of each; I did not re-break every guarantee to watch its test fail
(Day 45's CDN token and Day 47's token-spelling tests were checked that way).

## Covered

| Area | Must be refused | Test (file) |
| --- | --- | --- |
| Playback tokens | forged, expired, malformed | `forged_expired_and_malformed_tokens_are_refused` (keyserver `keys`) |
| | unknown key id, one spelling per token | `unknown_or_tampered_key_ids_are_refused`, `exactly_one_string_verifies_for_a_token` (core `playback`) |
| | another video, another session, cross-user | `a_token_only_opens_the_video_and_session_it_was_issued_for`, `a_token_must_describe_the_session_it_names` (`keys`) |
| | after the session ends or the video is deleted | `ending_the_session_or_deleting_the_video_stops_key_delivery_at_once` (`keys`) |
| | after enrolment is revoked | `key_delivery_rechecks_student_enrollment_and_ends_revoked_sessions` (`keys`) |
| | after a password reset | `a_password_reset_ends_every_playback_session_of_that_account` (`playback`) |
| | playlist without this session's token | `playlist_requests_need_this_sessions_valid_token` (`playback`) |
| Keys | foreign origin | `a_page_on_another_site_cannot_fetch_the_key_even_with_a_good_token` (`keys`) |
| | rapid fetching | `a_session_that_keeps_fetching_the_key_is_cut_off`, `ip_and_user_rate_limits_return_retry_after` (`keys`) |
| | a key sealed under another secret | `a_key_sealed_under_another_secret_is_an_error_not_a_leak` (`keys`) |
| | tampered stored playlist | `a_tampered_stored_playlist_is_never_passed_on` (`playback`) |
| Webhooks | unsigned, wrong signature, any content type | `anything_not_signed_by_the_provider_changes_nothing`, `an_unsigned_or_wrongly_signed_body_of_any_shape_changes_nothing`, `the_signature_is_the_credential_whatever_the_content_type_says` |
| | reformatted body | `the_signature_covers_the_exact_bytes_so_formatting_matters` |
| | replay, concurrent delivery | `the_same_event_delivered_again_changes_nothing`, `ten_simultaneous_deliveries_of_one_event_enroll_once`, `replaying_a_captured_body_under_a_made_up_event_id_still_enrolls_once` |
| | wrong amount or currency | `a_payment_for_a_different_amount_enrolls_nobody_and_is_flagged`, `a_higher_amount_or_a_foreign_currency_is_not_accepted_either` |
| | oversized body, forgery flood | `bodies_are_capped_but_larger_than_the_usual_api_limit`, `a_flood_of_forgeries_is_slowed_but_real_events_never_are` |
| | refund larger than the payment | `a_refund_larger_than_the_payment_is_flagged_and_moves_nothing`, `the_database_itself_refuses_refunds_past_the_payment` |
| Checkout | a price the client names, cross-site form, hostile ids and coupon codes | `a_price_the_client_names_is_never_used`, `a_cross_site_form_cannot_start_a_checkout_in_the_buyers_name`, `ids_that_are_not_ids_are_simply_not_found`, `hostile_coupon_codes_match_nothing_and_break_nothing` (`payments_negative`) |
| Uploads | zero, oversized, negative, wrong type, someone else's `owner_id` | `bad_requests_are_rejected_before_anything_is_created` (`video_upload`) |
| | a wrong-sized part, completing someone else's video, missing parts | `storage_itself_refuses_a_part_of_the_wrong_size...`, `only_creators_can_upload_and_nobody_else_can_touch_someone_elses_video`, `a_size_that_does_not_add_up_to_the_parts_held_is_refused_and_nothing_is_queued` |
| | path or control characters in a filename | `filenames_are_stripped_of_paths_and_control_characters` |
| Auth | five failures lock even the right password; a stranger cannot lock the owner out; a forged forwarded address cannot dodge the lockout | `five_failures_lock_further_attempts_even_with_the_right_password`, `a_stranger_cannot_lock_the_owner_out_from_another_address`, `a_forged_forwarded_for_prefix_cannot_dodge_the_lockout` |
| | refresh-token theft | `token_theft_detection_also_cuts_off_the_thiefs_access_token` (`hardening`) |
| | a logged-out or reset session | `logout_kills_the_access_token_immediately_not_after_fifteen_minutes`, `resetting_the_password_cuts_off_every_devices_access_token` |
| | cross-origin writes, CORS | `cross_origin_state_changing_requests_are_blocked`, `browsers_that_declare_a_cross_site_request_are_blocked_even_without_origin`, `cors_allows_only_the_web_app_origin_with_credentials` (`http_security`) |
| Authorisation | the role and ownership matrix | `authz_matrix` |

## Not covered

- **Live:** wrong stream key, expired window, second publisher, an unenrolled viewer of a live class. The `live` service
  is a stub (`check_stream_key` returns 501), so there is nothing to test yet.
- **Against staging, and nightly:** there is no staging host. The suite runs in-process on every push only. The plan's
  nightly run with a report to a channel does not exist.
- **A request to the key server with no `Origin`** is allowed on purpose (native players are judged on the token alone;
  `keys.rs`), not refused as the plan's list implied. The token still has to be valid.
- **The IDOR sweep with two real accounts** against a running stack: `authz_matrix` does it in-process, not end to end.
- **Replay of a share-link or CDN token after revocation** at a real CDN: the CDN is not real yet (Day 45).
