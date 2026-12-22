# Containers and the production stack

How Zeno is packaged and run on one host, what each promise is and where it is checked, and what is not done. The
files are `deploy/docker/` (images), `deploy/compose.prod.yml` (the stack), `deploy/caddy/Caddyfile` (the edge),
`deploy/postgres/` (TLS, roles, who may connect), `deploy/scripts/` (secrets, checks), and `deploy/compose.smoke.yml`
(a local trial of the same stack).

## Read this first: the API will not start in production yet

`crates/api/src/main.rs` refuses `APP_ENV=production` until there is a real mail transport and mandatory second-factor
for staff. Neither is built. So this stack is complete and tested, but it **cannot serve production traffic**: the
smoke test runs it with `APP_ENV=development`, where the API prints emails to its log. Do not put real users there.
Removing the refusal is a decision for the day those two exist, not a flag to flip.

## Images

| Image | Base | Contains | Runs as |
| --- | --- | --- | --- |
| `api`, `keyserver`, `live` | distroless `cc-debian13:nonroot` | the one binary | uid 65532 |
| `worker` | `debian:bookworm-slim` | `worker`, `key-rotation`, ffmpeg | uid 10001 |
| `web` | `node:22-bookworm-slim` | the Next standalone server | uid 1000 |

- Every base is pinned by digest in the Dockerfile. To update one, pull the new tag, copy its digest, rebuild, run
  `deploy/scripts/smoke.sh`, scan.
- The Rust images come from one build (`deploy/docker/rust.Dockerfile`, targets `api`, `keyserver`, `worker`, `live`),
  with `cargo-chef` so dependencies are a cached layer. Binaries are stripped.
- `api` and `keyserver` have no shell and no package manager. Their health check is the binary itself
  (`api --healthcheck`), which asks its own `/health`.
- **ffmpeg.** The worker uses Debian's packaged ffmpeg: signed by the Debian archive, visible to the image scanner, and
  the same family of build the CI worker tests run against. Its version is the one in the pinned Debian image's
  archive (the plan asked for a pinned, checksum-verified static build; this trades that for scanner visibility, and the
  base digest is the pin). It includes libx264, which is **GPL**. Running it on our own servers and sending viewers only
  the video it makes is not distribution of the program. Publishing the `worker` image to anyone else is, and would
  need the corresponding source offer for ffmpeg and x264. Keep that image private.
- `live` is a stub (every route answers 501; ingest is MediaMTX, not built). Its image builds but it is **not in the
  stack**.

## The stack

```
internet ─ 80/443 ─ caddy ─┬─ /v1/*  ─ api ─────┐
                           ├─ everything else ─ web      backend (internal, no route out):
                           └─ keys.…  ─ keyserver ───────  postgres · redis · api · keyserver · worker
                                                         egress: api, worker (object storage, payment provider)
```

- Only Caddy publishes ports. `web`, `api` and `keyserver` are on the `edge` network; the key server has **no route to
  the internet**; Postgres and Redis are on `backend` only, which is `internal`.
- Startup order: Postgres healthy → `migrate` (one-shot, the schema owner) → `api`, `keyserver`, `worker` → `caddy`.
- Every service: read-only root filesystem, all capabilities dropped (Caddy keeps `NET_BIND_SERVICE`; Postgres keeps
  the five it needs to fix ownership and drop to its own user), `no-new-privileges`, memory and CPU limits, rotated
  JSON logs (10 MB × 5), PID 1 reaped by `init`.
- Time zone is UTC everywhere. Day boundaries in the schema name their zone explicitly.
- `/dev/shm` is 512 MB for the worker (ffmpeg shares frames through it; Docker's 64 MB default is too small for large
  inputs), file descriptors 65536.
- Metrics (`METRICS_ADDR`, port 9100) are inside the compose networks. Caddy does not route to them. The `web`
  container shares the `edge` network with the API, so a compromised web server could read the API's metrics; that is
  accepted for now (the numbers are not secrets, see `observability.md`).

## Secrets

Secrets are files under `/run/secrets`, never environment variables. Every service reads `NAME_FILE` where it would read
`NAME` (`zeno_core::config::checked_var`): `NAME` and `NAME_FILE` together are refused, an unreadable file is an error
that names the setting and not the path, and a trailing newline is not part of the secret. `deploy/scripts/check-compose.sh`
fails if a variable that looks like a secret is set directly.

`deploy/scripts/init-secrets.sh` makes (never overwriting): the four role passwords and the admin password, the Redis
password, the three database URLs, the JWT, playback-token and content-key secrets, and a private CA with a certificate for
Postgres (valid 365 days, **renew it before it ends**; the CA is valid ten years). Back up `content_key_secret`
somewhere that is not this host: losing it makes every stored video key unreadable.

You provide: `s3_access_key`, `s3_secret_key`, `razorpay_key_id`, `razorpay_key_secret`, `razorpay_webhook_secret`.
Compose refuses to start if one is missing. `google_client_secret` is made empty, which means no Google sign-in; to switch
it on, see [google-sign-in.md](google-sign-in.md). `deploy/secrets/` is git-ignored; its directory is mode 700, which is what
protects the (world-readable, because containers run as other users) files inside.

## The database

- **TLS only.** `pg_hba.conf` allows `hostssl` from the compose subnet with SCRAM, refuses everything else (including any
  non-TLS connection). Services connect with `sslmode=verify-full` against the private CA. Requires sqlx's `tls-rustls`
  feature, now enabled.
- **Four roles** (`deploy/postgres/init-roles.sh`, created on first start only):
  `zeno_migrator` owns the schema and runs `api --migrate`; `zeno_app` is what the services use and can read and write
  rows but change no schema; `zeno_readonly` exists for analytics and sees nothing until someone grants it specific
  tables (the schema holds password hashes and wrapped keys, so there is no blanket grant); `zeno_backup` reads
  everything and writes nothing, for the backup job (`backups.md`). A database created before this role existed needs it
  made by hand, with the two statements in the script.
- Migration `0045` makes the two partition-upkeep functions run as their owner, because the API calls them at start and
  they create and drop tables. That is the only runtime schema change the application makes, and it is limited to those
  two functions.
- Not done: PgBouncer or other pooling beyond sqlx's pools (10 + 10 + about 6 connections against the default limit of
  100), per-role statement timeouts, Postgres major-version upgrade (the plan is `pg_dump` into a new volume with the new
  image, tested on a copy first; not scripted).

## Stopping

Each binary stops on SIGTERM (`zeno_core::shutdown::signal`). Before this day the key server and the live service
listened for Ctrl-C only, so `docker stop` would have waited out the grace period and killed them. `deploy/scripts/smoke.sh`
stops every service and records the time and exit code; the numbers from the last run are in the Day 43 notes of the
plan. `stop_grace_period`: api 45 s (10 s for queued mail, 10 s for view counts), keyserver 20 s, worker 60 s (a running
encode is cancelled and its job released at once), web and caddy 15 s, Postgres 60 s (fast shutdown).

## Running it

```
deploy/scripts/init-secrets.sh                 # once
cp deploy/prod.env.example deploy/prod.env     # fill in
docker compose --env-file deploy/prod.env -f deploy/compose.prod.yml up -d --build
```

A release: build new images, then `docker compose up -d`; `migrate` runs first and applies pending migrations
(forward-only; see the migration rules in `docs/backend.md`). Rolling back code is `ZENO_VERSION=<previous>`; migrations
are not rolled back.

Checks: `deploy/scripts/check-compose.sh` (static, fast), `deploy/scripts/smoke.sh` (builds and runs everything; CI's
`containers` job runs it and then scans each image with Trivy for fixable HIGH and CRITICAL findings).

## Not done

- **Edge rate limiting.** Stock Caddy has none; it needs a plugin (a custom build). Per-address limits are enforced in
  the API (webhooks, auth, key requests). The edge limits request body sizes and slow clients only.
- **Content-Security-Policy.** Not set: the player's origins (storage, CDN, the key host) must be listed from the real
  deployment, and a wrong policy breaks playback. Add it in report-only mode on staging first (Day 45).
- **The first real deployment.** Nothing here has run on a public host, with a real certificate, a real object store or
  real DNS. Staging (Day 45) is where those meet.
- **Prometheus/Grafana in the stack.** The rules and dashboard exist (`deploy/observability/`); nothing runs them.
- **Image signing**, SBOMs, and automatic base-image updates (Day 44). Backups and their limits are in `backups.md`.
- The `live` service is not deployed (stub).
