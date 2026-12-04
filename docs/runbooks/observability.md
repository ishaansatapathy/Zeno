# Observability runbook

What Zeno reports about itself, how to turn it on, and what to do when an alert fires. The alert rules are in
`deploy/observability/prometheus-alerts.yml`, the dashboard in `deploy/observability/grafana/zeno-overview.json`, and a
test fails if either asks for a metric nothing emits or an alert has no entry below.

## Turning it on

Each service (`api`, `keyserver`, `worker`) serves `GET /metrics` in the Prometheus text format when **`METRICS_ADDR`** is
set to an address, for example `10.0.0.5:9100`. Unset means off. The endpoint answers nothing else.

- **Bind it to an internal address and never publish it through the public proxy.** It has no authentication. Its labels
  hold route templates, status codes and fixed words only (a test checks that no id or caller-chosen text gets in), but the
  numbers still tell an attacker how busy the service is.
- Point Prometheus at each service (`deploy/observability/prometheus.example.yml`), load the rules, import the dashboard.
- Logs are separate: each request has an `x-request-id` (returned in the response and on every log line for that request).
  Given a failing request's id, search the logs for it.

## Alerts

Severity `page` means someone is woken; `warn` means look during the day.

### ApiHighErrorRate
More than 5% of API requests ended in a 5xx for five minutes. Open the dashboard, *API requests per second by status*, then
the *error ratio* panel. Find the route: query `topk(5, sum by (route) (rate(http_requests_total{status=~"5.."}[5m])))`.
Take a failing request's `x-request-id` from a user report or the access log and read that request's log lines. If the
database is the cause, see *DatabasePoolNearlyFull*. Roll back the last release if it started with one.

### ApiSlowRequests
The 99th percentile is over a second for ten minutes. Query the slowest routes with
`histogram_quantile(0.99, sum by (le, route) (rate(http_request_duration_seconds_bucket[5m])))`. A slow database shows as
*DatabasePoolNearlyFull* too. A slow dependency (object storage, the payment provider) shows in that route's logs.

### DatabasePoolNearlyFull
The API holds more than 90% of its connections. Check for a slow query holding them (`pg_stat_activity`, longest running
first), a route that has become slow, and whether a deploy changed the pool size. Raising the pool is a last resort: it moves
the limit to the database.

### EmailBacklog
A mail has been unsent for 15 minutes. Mail is sent by a retrying loop in the API; check the API logs for the mail
provider's errors, and that the provider's credentials have not expired. Mails expire; a long backlog means some are lost
(verification and reset links are the ones people notice).

### AccountErasureOverdue
An account deletion is past its date and not finished for two hours. This is a promise to a person. The API's erasure loop
rechecks blockers (holds, active students, unsettled balance, media in processing) every hour and retries storage deletion every
five minutes. Look at `account_erasures` for the row: a `blocker` explains a delay; no blocker with `erased_at` set means storage
objects are failing to delete (`account_erasure_objects` shows which and `retry_at`). Do not clear a row by hand.

### PaymentAmountMismatch
A payment arrived for a different amount than its order. **Do not fulfil it by hand.** The settlement path already refused to
enrol; read the order and the provider's event, decide with finance whether it is a provider error or a tampering attempt, and
follow `docs/runbooks/payments.md`.

### WebhookForgeries
More than 20 payment webhooks in ten minutes had no valid signature. Usually a misconfigured secret after a rotation (see the
secret rotation runbook) or a scanner. If the secret is right and the volume is large, the per-address limit already slows the
sender; consider blocking the address at the edge.

### TranscodeQueueStuck
A video has waited over ten minutes to be processed. Check the worker is running and scrapeable (*ServiceDown*), then the
dashboard's *Background jobs waiting* and *Worker jobs by outcome*. If jobs fail with `encode_error`, look at the worker log for
the encoder's message; `transient_error` points at storage or the database. The queue is also `jobs_pending{kind}`; one worker
runs one lane of each kind by default (`WORKER_CONCURRENCY`).

### JobsFailing
More than five jobs failed for good in an hour (`jobs_failed_last_hour`). `worker_job_rejections_total{code}` says why creators
were told their video was rejected (a rejection is the input's fault, not ours); a rise in `processing_failed` is ours. Read
`jobs.last_error` for the newest failures.

### KeyDenialsSpike
More than 30% of key requests were denied (403) for ten minutes. Denials are normal for revoked links, but a jump means one
of: a content key or signer was rotated and a service does not have the new one yet (see the rotation runbook), clocks are
skewed, or someone is probing. Compare with *API requests by status* for the playback routes.

### KeyServerErrors
The key server is returning 5xx: viewers cannot play. Check it can reach the database and Redis (`/health`, its log), then
whether it holds every active key version after a rotation. Restart is safe.

### ServiceDown
Prometheus cannot scrape a service for two minutes: the process is down, restarting, or `METRICS_ADDR` / the network path is
wrong. Check the process and its log first.

## Not done

These are in the original plan for this day and are **not built**; no alert is written for something nothing measures.

- **Distributed tracing** (OpenTelemetry spans from the API through the key server to the worker). Request ids exist in logs;
  they are not yet propagated to the other services.
- **Error tracking** (Sentry for Rust and the browser, with scrubbing).
- **Synthetic probe** (log in, play a canary video, fetch a key, every minute, from outside).
- **Alerts for disk, certificate expiry, missing backups and live ingest**: these need exporters or checks that do not exist
  yet (a node exporter, a certificate probe, a backup job that reports, the live service's own metrics).
- **Business dashboard** (sign-ups, enrolments, revenue) and **live-class** metrics.
- Metrics for the `live` crate.
