#!/usr/bin/env bash
# The negative security suite: forged, expired and cross-user tokens, spoofed webhooks, hostile uploads, cross-origin
# requests, lockouts. It is the test binaries listed in docs/security/negative-suite.md, run together, so "the guarantees
# still hold" is one command. Needs the dev stack (Postgres, Redis, MinIO: `docker compose -f deploy/docker-compose.yml up -d`).
#
#   scripts/negative-suite.sh
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
exec cargo test --locked -p zeno-keyserver --test keys \
  -p zeno-api --test playback --test webhooks --test payments_negative --test http_security --test hardening \
  --test video_upload --test streaming_upload --test login_sessions --test authz_matrix
