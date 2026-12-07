#!/usr/bin/env bash
# One encrypted logical backup of the database, with a manifest that a restore can be checked against.
#
#   DATABASE_URL[_FILE]          the database (a role that can read everything: zeno_backup in production)
#   BACKUP_RECIPIENT             an age public key, or
#   BACKUP_RECIPIENTS_FILE       a file of them. The matching private key is kept OFF this host.
#   BACKUP_DIR                   where to write (default /backups)
#   BACKUP_KEEP_DAYS             delete backups older than this (default and maximum 35)
#
# Writes zeno-<UTC time>.dump.age and .manifest, and last-success. It never writes an unencrypted copy.
set -euo pipefail

die() { echo "backup: $*" >&2; exit 1; }

# The longest a backup may be kept. A deleted account can still exist in one until it expires, so this is the privacy
# retention schedule's figure (BACKUP_DAYS in crates/api/src/privacy/retention.rs); a test keeps the two equal.
MAX_KEEP_DAYS=35

url=${DATABASE_URL:-}
[ -n "${DATABASE_URL_FILE:-}" ] && url=$(cat "$DATABASE_URL_FILE")
[ -n "$url" ] || die "set DATABASE_URL or DATABASE_URL_FILE"

recipients=()
[ -n "${BACKUP_RECIPIENTS_FILE:-}" ] && recipients+=(-R "$BACKUP_RECIPIENTS_FILE")
[ -n "${BACKUP_RECIPIENT:-}" ] && recipients+=(-r "$BACKUP_RECIPIENT")
[ "${#recipients[@]}" -gt 0 ] || die "set BACKUP_RECIPIENT or BACKUP_RECIPIENTS_FILE: a backup is never written unencrypted"

dir=${BACKUP_DIR:-/backups}
keep=${BACKUP_KEEP_DAYS:-$MAX_KEEP_DAYS}
[[ "$keep" =~ ^[0-9]+$ ]] && [ "$keep" -ge 1 ] && [ "$keep" -le "$MAX_KEEP_DAYS" ] \
  || die "BACKUP_KEEP_DAYS must be from 1 to $MAX_KEEP_DAYS"
[ -d "$dir" ] && [ -w "$dir" ] || die "$dir is not a writable directory"

umask 077
started=$(date +%s)
stamp=$(date -u +%Y%m%dT%H%M%SZ)
name="zeno-$stamp.dump.age"
partial=$(mktemp "$dir/.partial.XXXXXX")
trap 'rm -f "$partial"' EXIT

# One transaction holds a snapshot: the row counts in the manifest and the dump see exactly the same data, even while
# the application is writing.
coproc DB { psql "$url" -XqAt -v ON_ERROR_STOP=1; }
send() { printf '%s\n' "$1" >&"${DB[1]}"; }
ask() { send "$1"; IFS= read -r answer <&"${DB[0]}" || die "the database session ended (see the error above)"; }

send "begin isolation level repeatable read read only;"
ask "select pg_export_snapshot();"; snapshot=$answer
ask "select coalesce(max(version), 0) from _sqlx_migrations where success;"; schema=$answer
counts=""
for table in users videos video_keys courses enrollments orders payments ledger_entries; do
  ask "select count(*) from $table;"
  counts+="count_$table=$answer"$'\n'
done

pg_dump "$url" --format=custom --no-owner --no-privileges --snapshot="$snapshot" | age "${recipients[@]}" -o "$partial"

send "commit;"
send '\q'
wait "$DB_PID" 2>/dev/null || true

[ -s "$partial" ] || die "the dump is empty"
sha=$(sha256sum "$partial" | cut -d' ' -f1)
bytes=$(wc -c <"$partial" | tr -d ' ')
mv "$partial" "$dir/$name"
{
  echo "created_at=$stamp"
  echo "schema_version=$schema"
  echo "sha256=$sha"
  echo "bytes=$bytes"
  printf '%s' "$counts"
} >"$dir/$name.manifest"

# Expiry goes by the time in the name, not the file's modification time, which copying resets.
cutoff=$(date -u -d "@$(($(date +%s) - keep * 86400))" +%Y%m%dT%H%M%SZ)
for old in "$dir"/zeno-*.dump.age; do
  [ -e "$old" ] || continue
  taken=${old##*/zeno-}
  taken=${taken%.dump.age}
  if [[ "$taken" < "$cutoff" ]]; then
    rm -f "$old" "$old.manifest"
    echo "expired ${old##*/}"
  fi
done

date -u +%Y-%m-%dT%H:%M:%SZ >"$dir/last-success"
echo "wrote $name ($bytes bytes, schema $schema) in $(($(date +%s) - started)) s"
