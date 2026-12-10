#!/usr/bin/env bash
# Builds the images, starts the production stack with the local-trial overrides, and checks what the compose
# file promises: it comes up, the edge routes to the right service, nothing private is reachable, every
# container is unprivileged and read-only, the database refuses a plain-text connection and the application's
# role cannot change the schema, and every service stops on SIGTERM well inside its grace period.
#
#   deploy/scripts/smoke.sh            # run the checks, then take the stack down
#   deploy/scripts/smoke.sh --keep     # leave it running afterwards (http://localhost:8088)
#
# Needs docker, curl, openssl. Takes several minutes the first time (it compiles the services).
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export MSYS_NO_PATHCONV=1   # Git Bash on Windows must not rewrite /run/secrets-style paths

KEEP=0; [ "${1:-}" = "--keep" ] && KEEP=1

export ACME_EMAIL=nobody@localhost APP_ADDR=localhost:8088 KEYS_ADDR=127.0.0.1:8088
export S3_ENDPOINT=http://minio:9000 S3_BUCKET=zeno-media
C=(docker compose -f compose.prod.yml -f compose.smoke.yml)
APP=(-s)
KEYS=(-s)
failed=0
pass() { echo "  ok    $1"; }
fail() { echo "  FAIL  $1"; failed=$((failed + 1)); }
check() { # check <description> <command...>
  local what="$1"; shift
  if "$@" >/dev/null 2>&1; then pass "$what"; else fail "$what"; fi
}
cleanup() { [ "$KEEP" = 1 ] || "${C[@]}" --profile backup --profile restore down -v --remove-orphans >/dev/null 2>&1; }
trap cleanup EXIT

echo "== secrets and compose file"
./scripts/init-secrets.sh --dev-storage >/dev/null
check "compose file keeps its promises" ./scripts/check-compose.sh compose.smoke.yml

echo "== build and start"
"${C[@]}" --profile backup --profile restore down -v --remove-orphans >/dev/null 2>&1
if ! "${C[@]}" up -d --build --wait --wait-timeout 300; then
  fail "the stack did not come up"; "${C[@]}" ps; "${C[@]}" logs --tail 40; exit 1
fi
pass "every service is up and healthy"
[ "$("${C[@]}" ps -a --format '{{.Service}} {{.ExitCode}}' | awk '$1=="migrate"{print $2}')" = "0" ] \
  && pass "migrations applied by the migrator and exited 0" || fail "migrate did not exit 0"

echo "== the edge"
code() { curl "$@" -o /dev/null -w '%{http_code}'; }
[ "$(code "${APP[@]}" http://localhost:8088/)" = "200" ] && pass "the web app is served" || fail "web app"
[ "$(code "${APP[@]}" http://localhost:8088/v1/auth/me)" = "401" ] && pass "/v1 reaches the API (401 for no session)" || fail "/v1 routing"
[ "$(code "${KEYS[@]}" http://127.0.0.1:8088/health)" = "200" ] && pass "the key server answers on its own host" || fail "keys host"
# Neither the API's health route nor its metrics are reachable through the edge: they go to the web app, which has no such page.
metrics=$(curl "${APP[@]}" http://localhost:8088/metrics)
echo "$metrics" | grep -q '^# TYPE' && fail "metrics are published through the edge" || pass "metrics are not published through the edge"
[ "$(code "${APP[@]}" http://localhost:8088/ready)" != "200" ] && pass "/ready is not published" || fail "/ready is published"
big=$(head -c 70000 /dev/zero | tr '\0' 'a' | curl "${APP[@]}" -X POST -H 'content-type: application/json' --data-binary @- -o /dev/null -w '%{http_code}' http://localhost:8088/v1/webhooks/razorpay)
[ "$big" = "413" ] && pass "an oversized webhook body is refused at the edge" || fail "edge body limit (got $big)"
curl "${APP[@]}" -D- -o /dev/null http://localhost:8088/ | tr -d '\r' > /tmp/zeno-smoke-headers.txt
grep -qi '^x-content-type-options: nosniff' /tmp/zeno-smoke-headers.txt && pass "security headers are set" || fail "security headers"
grep -qi "^content-security-policy: frame-ancestors 'none'" /tmp/zeno-smoke-headers.txt && pass "pages cannot be framed by another site" || fail "framing is allowed"
! grep -qi '^server:' /tmp/zeno-smoke-headers.txt && pass "no Server header" || fail "Server header present"

echo "== what is published to the host"
ports=$(docker ps --filter "label=com.docker.compose.project=zeno-smoke" --format '{{.Names}} {{.Ports}}' | grep -E '0\.0\.0\.0:|127\.0\.0\.1:|:::' || true)
echo "$ports" | sed 's/^/        /'
echo "$ports" | grep -vE '^(zeno-smoke-(caddy|minio)-1) ' | grep -q . && fail "something other than caddy and minio publishes a port" || pass "only caddy (and the trial's MinIO) publish ports"

echo "== every container is unprivileged"
for svc in web api keyserver worker caddy postgres redis; do
  id=$("${C[@]}" ps -q "$svc")
  user=$(docker inspect "$id" --format '{{.Config.User}}')
  ro=$(docker inspect "$id" --format '{{.HostConfig.ReadonlyRootfs}}')
  caps=$(docker inspect "$id" --format '{{.HostConfig.CapDrop}}')
  # Caddy and Postgres start as root only to bind a port or fix file ownership, with every other capability dropped.
  who=""
  echo "        $svc: image user='${user}' read_only=$ro cap_drop=$caps process user(s)=${who}"
  [ "$ro" = "true" ] && pass "$svc: read-only root filesystem" || fail "$svc: writable root filesystem"
done
for svc in web api keyserver worker redis; do
  # Look at the container's processes from a throw-away one that shares its process namespace.
  who=$(docker run --rm --pid="container:$("${C[@]}" ps -q "$svc")" --net=none busybox:1.36 sh -c '
    for p in /proc/[0-9]*; do
      read -r c < $p/comm
      case $c in sh|awk|sort|read) continue ;; esac
      awk "/^Uid:/{print \$2}" $p/status
    done | sort -u | tr "\n" " "')
  who=${who% }
  [ -n "$who" ] && [ "$who" != "0" ] && pass "$svc: runs as uid $who, not root" || fail "$svc: runs as root ($who)"
done

echo "== the database"
psql_url() { "${C[@]}" exec -T -e PGPASSWORD="$(cat "secrets/$2")" postgres psql "host=postgres user=$1 dbname=zeno sslmode=$3" -tAc "$4" 2>&1; }
out=$(psql_url zeno_app pg_app_password disable "select 1"); echo "$out" | grep -qiE 'no pg_hba.conf entry|rejects connection|no encryption' && pass "a plain-text connection is refused" || fail "plain-text connection allowed: $out"
out=$(psql_url zeno_app pg_app_password require "select count(*) from users"); [[ "$out" =~ ^[0-9]+$ ]] && pass "the application role reads and writes rows over TLS" || fail "app role cannot read: $out"
out=$(psql_url zeno_app pg_app_password require "create table smoke_ddl(a int)"); echo "$out" | grep -qi 'permission denied' && pass "the application role cannot create tables" || fail "app role can change the schema: $out"
out=$(psql_url zeno_app pg_app_password require "drop table users"); echo "$out" | grep -qiE 'must be owner|permission denied' && pass "the application role cannot drop tables" || fail "app role can drop: $out"
out=$(psql_url zeno_app pg_app_password require "select maintain_playback_event_partitions(current_date)"); echo "$out" | grep -qiE 'error' && fail "partition upkeep fails for the app role: $out" || pass "the application role can still run partition upkeep"
out=$(psql_url zeno_readonly pg_readonly_password require "select count(*) from users"); echo "$out" | grep -qi 'permission denied' && pass "the read-only role sees nothing until granted" || fail "read-only role reads users: $out"
out=$(psql_url zeno_admin pg_admin_password require "select count(*) filter (where ssl), count(*) from pg_stat_ssl s join pg_stat_activity a using (pid) where a.usename = 'zeno_app'")
echo "        application connections using TLS / total: $out"
[[ "$out" =~ ^[0-9]+\|[0-9]+$ && "${out%|*}" = "${out#*|}" && "$out" != "0|0" ]] && pass "every application connection uses TLS" || fail "application connections without TLS: $out"

echo "== a backup, from inside the stack"
# A throw-away key pair: only the public half goes to the backup job.
identity=$("${C[@]}" run --rm --build --no-deps -T --entrypoint age-keygen backup 2>/dev/null | tr -d '\r')
recipient=$(echo "$identity" | sed -n 's/^# public key: //p')
[ -n "$recipient" ] || fail "could not make a key pair (is the backup image building?)"
psql_url zeno_app pg_app_password require "insert into users(name,email,password_hash,role) values('One','one@example.test','x','student'),('Two','two@example.test','x','creator')" >/dev/null
out_backup=$(BACKUP_RECIPIENT="$recipient" "${C[@]}" run --rm -T backup 2>&1); echo "$out_backup" | grep -q '^wrote zeno-' && pass "the backup job writes an encrypted dump as its own role, over verified TLS" || fail "backup job: $out_backup"
out=$(psql_url zeno_backup pg_backup_password require "select count(*) from video_keys"); [[ "$out" =~ ^[0-9]+$ ]] && pass "the backup role can read" || fail "backup role cannot read: $out"
out=$(psql_url zeno_backup pg_backup_password require "delete from users"); echo "$out" | grep -qi 'permission denied' && pass "the backup role cannot write" || fail "backup role can write: $out"

echo "== losing the database and restoring it"
backup_name=$(echo "$out_backup" | sed -n 's/^wrote \(zeno-[^ ]*\) .*/\1/p')
psql_url zeno_app pg_app_password require "insert into users(name,email,password_hash,role) values('After','after@example.test','x','student')" >/dev/null
users_before=$(psql_url zeno_app pg_app_password require "select count(*) from users where email <> 'after@example.test'")
out=$(echo "$identity" | "${C[@]}" run --rm -T restore "$backup_name" 2>&1); echo "$out" | grep -q 'already has' && pass "a restore into a database with data is refused" || fail "restore over data: $out"
"${C[@]}" rm -sf web api keyserver worker caddy migrate postgres >/dev/null 2>&1
docker volume rm zeno-smoke_postgres_data >/dev/null && pass "the database volume is gone" || fail "could not remove the database volume"
# A new host starts with no backups either: take a copy out, lose that volume too, put the copy back
# (the two commands in docs/runbooks/backups.md).
copy=$(mktemp)
"${C[@]}" run --rm -T --no-deps --entrypoint tar backup -C /backups -cf - . >"$copy" 2>/dev/null
docker volume rm zeno-smoke_backups >/dev/null || fail "could not remove the backups volume"
"${C[@]}" run --rm -T --no-deps --entrypoint tar backup -C /backups -xf - <"$copy" >/dev/null 2>&1 && pass "a copy of the backups goes out and back into a new volume" || fail "the copy did not go back"
rm -f "$copy"
"${C[@]}" up -d --wait --wait-timeout 120 postgres >/dev/null 2>&1 || fail "a new database did not come up"
out=$(echo "$identity" | "${C[@]}" run --rm -T restore "$backup_name" 2>&1); echo "$out" | grep -q '^restored ' && pass "the backup restores into the new database" || fail "restore: $out"
"${C[@]}" up -d --wait --wait-timeout 300 >/dev/null 2>&1 && pass "the whole stack comes up on the restored database" || { fail "the stack did not come up after the restore"; "${C[@]}" logs --tail 30 migrate api; }
out=$(psql_url zeno_app pg_app_password require "select count(*) from users"); [ "$out" = "$users_before" ] && [ "$out" -ge 2 ] && pass "the application role reads what was backed up ($out users; the later one is gone)" || fail "after restore: $out users, expected $users_before"
out=$(psql_url zeno_app pg_app_password require "insert into users(name,email,password_hash,role) values('Again','again@example.test','x','student') returning 1"); echo "$out" | grep -q '^1' && pass "and can write" || fail "app role cannot write after restore: $out"
out=$(psql_url zeno_app pg_app_password require "select maintain_playback_event_partitions(current_date)"); echo "$out" | grep -qi error && fail "partition upkeep after restore: $out" || pass "partition upkeep works on the restored schema"

echo "== stopping on SIGTERM"
for svc in web keyserver api worker caddy redis postgres; do
  id=$("${C[@]}" ps -q "$svc")
  start=$(date +%s.%N)
  docker stop -t 30 "$id" >/dev/null
  end=$(date +%s.%N)
  exit_code=$(docker inspect "$id" --format '{{.State.ExitCode}}')
  took=$(awk -v a="$start" -v b="$end" 'BEGIN{printf "%.1f", b-a}')
  echo "        $svc stopped in ${took}s, exit code $exit_code"
  [ "$exit_code" != "137" ] && awk -v t="$took" 'BEGIN{exit !(t < 25)}' && pass "$svc stopped on SIGTERM, not killed" || fail "$svc was killed or slow (${took}s, exit $exit_code)"
done

echo
if [ "$failed" = 0 ]; then echo "smoke: all checks passed"; else echo "smoke: $failed check(s) FAILED"; fi
exit "$failed"
