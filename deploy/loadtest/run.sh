#!/usr/bin/env bash
# Runs one k6 scenario from a container (the image is pinned by digest) against an API that is already running.
#
#   deploy/loadtest/run.sh catalog|login|webhook   [VAR=value ...]     e.g.  RATES=100,200 HOLD=20s
#
# BASE defaults to the host's port 8080 as seen from the container. See README.md for how to start the API for this.
set -euo pipefail
export MSYS_NO_PATHCONV=1
scenario=${1:?usage: run.sh catalog|login|webhook [VAR=value ...]}; shift || true
dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/k6"
host_path() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }
env_args=()
for pair in "$@"; do env_args+=(-e "$pair"); done
exec docker run --rm -i -v "$(host_path "$dir"):/k6:ro" "${env_args[@]}" \
  grafana/k6@sha256:3d8e5c7f1d53ec59408c2ffbd9943602a0985ffcbd4a2430ec00f3ffca89796e \
  run --quiet "/k6/$scenario.js"
