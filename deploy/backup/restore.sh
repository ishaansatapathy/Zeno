#!/usr/bin/env bash
# Restores one backup into an EMPTY database: the real thing, after a loss (docs/runbooks/backups.md).
# restore-drill.sh is the rehearsal that touches nothing.
#
#   restore.sh <zeno-….dump.age> < age-identity-file
#
# The private key arrives on standard input, so it is never written to this machine's disk.
#
#   DATABASE_URL[_FILE]   the empty database, as the role that is to own the schema (zeno_migrator)
#   BACKUP_DIR            where the backups are (default /backups)
set -euo pipefail

die() { echo "restore: $*" >&2; exit 1; }

url=${DATABASE_URL:-}
[ -n "${DATABASE_URL_FILE:-}" ] && url=$(cat "$DATABASE_URL_FILE")
[ -n "$url" ] || die "set DATABASE_URL or DATABASE_URL_FILE"

name=${1:-}
[ -n "$name" ] || die "usage: zeno-restore <zeno-….dump.age> < age-identity-file"
file="${BACKUP_DIR:-/backups}/${name##*/}"
[ -f "$file" ] && [ -f "$file.manifest" ] || die "no such backup with a manifest: $file"
[ "$(sha256sum "$file" | cut -d' ' -f1)" = "$(sed -n 's/^sha256=//p' "$file.manifest")" ] \
  || die "$file does not match its checksum"

# Never over existing data: a restore that merges into a live database destroys both.
tables=$(psql "$url" -XqAt -c "select count(*) from pg_tables where schemaname = 'public'")
[ "$tables" = 0 ] || die "the database already has $tables tables. Restore only into a new, empty one."

# All or nothing: a failure halfway leaves the database empty again.
age -d -i - "$file" | pg_restore --dbname="$url" --no-owner --no-privileges --single-transaction --exit-on-error
echo "restored ${name##*/}"
