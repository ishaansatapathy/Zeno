#!/usr/bin/env bash
# Reads the fully resolved compose file and fails if a promise in its header is broken. It needs the
# secrets directory (run init-secrets.sh --dev-storage first) and docker, and starts nothing.
#
#   deploy/scripts/check-compose.sh [extra compose files...]
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
files=(-f compose.prod.yml)
for extra in "$@"; do files+=(-f "$extra"); done
export ACME_EMAIL=${ACME_EMAIL:-ops@example.com} APP_ADDR=${APP_ADDR:-app.example.com} KEYS_ADDR=${KEYS_ADDR:-keys.example.com}
export S3_ENDPOINT=${S3_ENDPOINT:-https://storage.example.com} S3_BUCKET=${S3_BUCKET:-zeno}

py=
for candidate in python3 python; do "$candidate" -c "" >/dev/null 2>&1 && { py=$candidate; break; }; done
[ -n "$py" ] || { echo "python is required" >&2; exit 2; }
docker compose "${files[@]}" config --format json | "$py" -I -c '
import json, sys
cfg = json.load(sys.stdin)
problems = []
ours = {"web", "migrate", "api", "keyserver", "worker"}
state = {"postgres", "redis"}
for name, svc in cfg["services"].items():
    ports = svc.get("ports") or []
    # Only the proxy publishes ports (the trial adds MinIO, bound to loopback, for browser uploads).
    for port in ports:
        host = port.get("host_ip", "")
        if name == "caddy" or (name == "minio" and host == "127.0.0.1"):
            continue
        published = port.get("published")
        problems.append(f"{name}: publishes port {published}")
    if name in ours | state | {"caddy"}:
        if not svc.get("read_only"):
            problems.append(f"{name}: root filesystem is writable")
        if "ALL" not in (svc.get("cap_drop") or []):
            problems.append(f"{name}: does not drop all capabilities")
        if "no-new-privileges:true" not in (svc.get("security_opt") or []):
            problems.append(f"{name}: can gain privileges")
        if not svc.get("deploy", {}).get("resources", {}).get("limits", {}).get("memory"):
            problems.append(f"{name}: has no memory limit")
        if not svc.get("logging", {}).get("options", {}).get("max-size"):
            problems.append(f"{name}: logs are not rotated")
        if not svc.get("stop_grace_period"):
            problems.append(f"{name}: has no stop_grace_period")
    if name in ours:
        for key, value in (svc.get("environment") or {}).items():
            upper = key.upper()
            looks_secret = any(w in upper for w in ("SECRET", "PASSWORD", "TOKEN", "KEY", "DATABASE_URL", "REDIS_URL"))
            if looks_secret and not upper.endswith("_FILE") and upper not in {"S3_PATH_STYLE", "RAZORPAY_KEY_ID"} \
               and "KEYSERVER" not in upper and upper != "KEY_SERVER_URL":
                problems.append(f"{name}: {key} is set in the environment; use {key}_FILE")
    if name == "caddy":
        pass
nets = cfg.get("networks", {})
backend = nets.get("backend", {})
if not backend.get("internal"):
    problems.append("the backend network is not internal")
for name in state:
    attached = set((cfg["services"][name].get("networks") or {}).keys())
    if attached != {"backend"}:
        problems.append(f"{name}: is on {sorted(attached)}, expected only backend")
if "egress" in (cfg["services"]["keyserver"].get("networks") or {}):
    problems.append("keyserver: has a route to the internet")
if problems:
    print("\n".join("FAIL " + p for p in problems)); sys.exit(1)
print("compose checks passed:", len(cfg["services"]), "services")
'
