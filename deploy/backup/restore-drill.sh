#!/usr/bin/env bash
# Restores a backup into a throw-away database and checks that what came back is usable. Changes nothing but a
# temporary container and network, which it removes.
#
#   CONTENT_KEY_SECRET=… deploy/backup/restore-drill.sh <zeno-….dump.age> <age identity file>
#
# The content key comes from your escrow copy, not from the running server: opening every video's key with it is the
# point. A rotated deployment gives CONTENT_KEY_SECRETS and CONTENT_KEY_ACTIVE instead.
#
# Checks, in order, and times each:
#   1. the file matches its checksum and the manifest includes the required row counts
#   2. it decrypts with the identity and restores without an error
#   3. the current code's migrations apply on top (a backup from newer code than this checkout fails here)
#   4. row counts equal what the backup's manifest recorded from the same snapshot
#   5. the ledger agrees with itself (`api --check-integrity`)
#   6. every wrapped content key opens with the escrowed secret (`key-rotation verify`)
#
# Needs docker and the images zeno/api, zeno/worker and zeno/backup (build them from deploy/docker/).
set -uo pipefail
export MSYS_NO_PATHCONV=1

backup=${1:-}; identity=${2:-}
[ -f "$backup" ] && [ -f "$identity" ] || { echo "usage: $0 <backup.dump.age> <age identity file>" >&2; exit 2; }
manifest="$backup.manifest"
[ -f "$manifest" ] || { echo "no manifest beside the backup: $manifest" >&2; exit 2; }
[ -n "${CONTENT_KEY_SECRET:-}${CONTENT_KEY_SECRETS:-}" ] || { echo "give the escrowed CONTENT_KEY_SECRET (or CONTENT_KEY_SECRETS and CONTENT_KEY_ACTIVE)" >&2; exit 2; }

prefix=${ZENO_IMAGE_PREFIX:-zeno}; version=${ZENO_VERSION:-dev}
pg_image=postgres:16-alpine
id="zeno-drill-$$"
host_path() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$(realpath "$1")"; else realpath "$1"; fi; }
value() { sed -n "s/^$1=//p" "$manifest"; }
counted_tables=(users videos video_keys courses enrollments orders payments ledger_entries)
read_count() {
  awk -v key="count_$1=" '
    index($0, key) == 1 { matches++; count = substr($0, length(key) + 1) }
    END { if (matches != 1 || count !~ /^[0-9]+$/) exit 1; print count }
  ' "$manifest"
}
validate_counts() {
  local table
  for table in "${counted_tables[@]}"; do
    if ! read_count "$table" >/dev/null; then
      echo "        $table: expected exactly one non-negative row count" >&2
      return 1
    fi
  done
}
cleanup() { docker rm -f "$id" >/dev/null 2>&1; docker network rm "$id" >/dev/null 2>&1; }

failed=0
begun=$(date +%s%N)
step() { # step <description> <command...>
  local what="$1" from took; shift
  from=$(date +%s%N)
  if "$@"; then
    took=$(awk -v a="$from" -v b="$(date +%s%N)" 'BEGIN{printf "%.1f", (b-a)/1e9}')
    echo "  ok    $what (${took}s)"
  else
    echo "  FAIL  $what"; failed=$((failed + 1)); return 1
  fi
}

checksum() { [ "$(sha256sum "$backup" | cut -d' ' -f1)" = "$(value sha256)" ]; }
start_database() {
  docker network create "$id" >/dev/null || return 1
  # Only on its own network, with no published port: the copy holds real people's data.
  docker run -d --name "$id" --network "$id" -e POSTGRES_PASSWORD=drill -e POSTGRES_DB=zeno "$pg_image" >/dev/null || return 1
  for _ in $(seq 1 60); do
    docker exec "$id" psql -h 127.0.0.1 -U postgres -d zeno -tAc 'select 1' >/dev/null 2>&1 && return 0
    sleep 1
  done
  return 1
}
url="postgres://postgres:drill@$id:5432/zeno"
restore() {
  # As whoever runs the drill: the identity file and the backup are theirs, and usually readable by nobody else.
  docker run --rm --network "$id" --user "$(id -u):$(id -g)" --entrypoint bash \
    -v "$(host_path "$backup"):/in/backup:ro" -v "$(host_path "$identity"):/in/identity:ro" \
    "$prefix/backup:$version" -c "set -o pipefail; age -d -i /in/identity /in/backup | pg_restore --dbname='$url' --no-owner --no-privileges --exit-on-error"
}
migrate() { docker run --rm --network "$id" -e DATABASE_URL="$url" "$prefix/api:$version" --migrate >/dev/null; }
counts() {
  local table expected got bad=0
  for table in "${counted_tables[@]}"; do
    expected=$(read_count "$table") || return 1
    if ! got=$(docker exec "$id" psql -U postgres -d zeno -v ON_ERROR_STOP=1 -tAc "select count(*) from $table" | tr -d '\r'); then
      echo "        $table: could not count restored rows" >&2
      bad=1
    elif [ "$got" != "$expected" ]; then
      echo "        $table: backup had $expected, restored $got" >&2
      bad=1
    fi
  done
  return $bad
}
integrity() { docker run --rm --network "$id" -e DATABASE_URL="$url" "$prefix/api:$version" --check-integrity; }
keys() {
  docker run --rm --network "$id" --entrypoint /usr/local/bin/key-rotation -e DATABASE_URL="$url" \
    -e CONTENT_KEY_SECRET -e CONTENT_KEY_SECRETS -e CONTENT_KEY_ACTIVE "$prefix/worker:$version" verify
}

echo "restore drill: $(basename "$backup") (taken $(value created_at), schema $(value schema_version), $(value bytes) bytes)"
step "the file matches its checksum" checksum || exit 1
step "the manifest has all required row counts" validate_counts || exit 1
trap cleanup EXIT
step "a throw-away database is up" start_database || exit 1
step "decrypts and restores" restore || exit 1
step "this code's migrations apply on top" migrate || exit 1
step "row counts match the manifest" counts
step "the ledger agrees with itself" integrity
step "every video key opens with the escrowed secret" keys

total=$(awk -v a="$begun" -v b="$(date +%s%N)" 'BEGIN{printf "%.1f", (b-a)/1e9}')
echo
if [ "$failed" = 0 ]; then
  echo "restore drill passed in ${total}s. This is the database only: object storage and a playback of a video are not part of it."
else
  echo "restore drill FAILED: $failed check(s), after ${total}s"
fi
exit "$failed"
