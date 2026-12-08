#!/usr/bin/env bash
# The backup and the restore drill, tested end to end on a made-up database: a backup is taken while rows are being
# written, restored and checked; then each way it should fail is tried. Used by CI. Needs docker and the images
# zeno/api, zeno/worker and zeno/backup.
set -uo pipefail
export MSYS_NO_PATHCONV=1
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

prefix=${ZENO_IMAGE_PREFIX:-zeno}; version=${ZENO_VERSION:-dev}
id="zeno-drilltest-$$"
work=$(mktemp -d)
host_path() { if command -v cygpath >/dev/null 2>&1; then cygpath -m "$1"; else echo "$1"; fi; }
cleanup() { docker rm -f "$id" >/dev/null 2>&1; docker network rm "$id" >/dev/null 2>&1; rm -rf "$work"; }
trap cleanup EXIT

failed=0
pass() { echo "ok    $1"; }
fail() { echo "FAIL  $1"; failed=$((failed + 1)); }

# A made-up secret and the key of one made-up video sealed with it (AES-256-GCM, bound to the video's id).
SECRET="AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8="
OTHER="Hx4dHBsaGRgXFhUUExIREA8ODQwLCgkIBwYFBAMCAQA="
VIDEO="00000000-0000-4000-8000-000000000001"
WRAPPED="01cbf0a38e4a857a5ae2db63b045bbb3b6fe920e3ab3fdf5a8797b516cc0c1dd653229a29ab01ac0ae47427e74"

docker network create "$id" >/dev/null || exit 1
docker run -d --name "$id" --network "$id" -e POSTGRES_PASSWORD=drill -e POSTGRES_DB=zeno postgres:16-alpine >/dev/null || exit 1
for _ in $(seq 1 60); do
  docker exec "$id" psql -h 127.0.0.1 -U postgres -d zeno -tAc 'select 1' >/dev/null 2>&1 && break
  sleep 1
done
url="postgres://postgres:drill@$id:5432/zeno"
docker run --rm --network "$id" -e DATABASE_URL="$url" "$prefix/api:$version" --migrate >/dev/null || { echo "migrate failed"; exit 1; }
sql() { docker exec -i "$id" psql -U postgres -d zeno -v ON_ERROR_STOP=1 -qtA "$@"; }
sql <<SQL || exit 1
insert into users(id,name,email,password_hash,role) values
  ('00000000-0000-4000-8000-0000000000aa','Drill Owner','drill@example.test','x','creator');
insert into videos(id,owner_id,title,original_filename,content_type,size_bytes,part_size,source_key)
  values ('$VIDEO','00000000-0000-4000-8000-0000000000aa','Drill video','v.mp4','video/mp4',1,5242880,'drill');
insert into video_keys(video_id,wrapped_key,rotation_secs) values ('$VIDEO', decode('$WRAPPED','hex'), 30);
SQL

mkdir -p "$work/backups" "$work/keys"
chmod 777 "$work/backups" "$work/keys"   # the backup image runs as its own user
docker run --rm --entrypoint sh -v "$(host_path "$work/keys"):/keys" "$prefix/backup:$version" \
  -c 'age-keygen -o /keys/identity 2>/dev/null && age-keygen -y /keys/identity > /keys/recipient && age-keygen -o /keys/other 2>/dev/null && chmod 644 /keys/*' || exit 1
recipient=$(cat "$work/keys/recipient")

take_backup() { # take_backup [extra docker args...]
  docker run --rm --network "$id" -v "$(host_path "$work/backups"):/backups" -e DATABASE_URL="$url" "$@" "$prefix/backup:$version"
}

# Without a recipient nothing at all is written.
if take_backup >/dev/null 2>&1; then fail "a backup was taken without a recipient"; else
  [ -z "$(ls "$work/backups")" ] && pass "no recipient, no backup" || fail "something was written without a recipient"; fi
if take_backup -e BACKUP_RECIPIENT="$recipient" -e BACKUP_KEEP_DAYS=36 >/dev/null 2>&1; then
  fail "retention beyond the schedule was accepted"; else pass "retention beyond 35 days is refused"; fi

# An old backup (by the time in its name) and a recent one: only the old one is expired.
old="zeno-$(date -u -d "@$(($(date +%s) - 36 * 86400))" +%Y%m%dT%H%M%SZ).dump.age"
recent="zeno-$(date -u -d "@$(($(date +%s) - 34 * 86400))" +%Y%m%dT%H%M%SZ).dump.age"
: >"$work/backups/$old"; : >"$work/backups/$old.manifest"; : >"$work/backups/$recent"

# Rows keep arriving while the backup runs: the manifest and the dump must still agree.
sql -c "do \$\$ begin for i in 1..500 loop
  insert into users(name,email,password_hash,role) values('Busy', 'busy' || i || '@example.test', 'x', 'student');
  commit; perform pg_sleep(0.02); end loop; end \$\$" &
writer=$!
for _ in $(seq 1 60); do [ "$(sql -c 'select count(*) from users' | tr -d '\r')" -gt 5 ] && break; sleep 0.5; done
take_backup -e BACKUP_RECIPIENT="$recipient" >"$work/out" 2>&1 && pass "a backup was taken" || { fail "backup failed"; cat "$work/out"; }
wait "$writer" || fail "the writer failed"
# The image writes files only it can read; an operator copying them out does what this does.
docker run --rm --user 0 --entrypoint sh -v "$(host_path "$work/backups"):/backups" "$prefix/backup:$version" -c 'chmod 644 /backups/*'
backup=$(ls "$work/backups"/zeno-*.dump.age | sort | tail -n 1)
in_backup=$(sed -n 's/^count_users=//p' "$backup.manifest"); in_database=$(sql -c 'select count(*) from users' | tr -d '\r')
[ "${in_backup:-0}" -gt 1 ] && [ "$in_backup" -lt "$in_database" ] \
  && pass "it was taken mid-writes ($in_backup of the $in_database users)" || fail "the backup did not overlap the writes ($in_backup, $in_database)"
[ ! -e "$work/backups/$old" ] && [ ! -e "$work/backups/$old.manifest" ] && pass "the 36-day-old backup expired" || fail "old backup kept"
[ -e "$work/backups/$recent" ] && pass "the 34-day-old backup was kept" || fail "recent backup removed"
[ -s "$work/backups/last-success" ] && pass "last-success was written" || fail "no last-success"
head -c 21 "$backup" | grep -q 'age-encryption.org/v1' && pass "the file is age-encrypted" || fail "the backup is not encrypted"
grep -q 'drill@example.test' "$backup" && fail "an email address is readable in the backup" || pass "no email address is readable in the file"

drill() { CONTENT_KEY_SECRET="$1" ZENO_IMAGE_PREFIX="$prefix" ZENO_VERSION="$version" ./deploy/backup/restore-drill.sh "$2" "$3" >"$work/drill.log" 2>&1; }

if drill "$SECRET" "$backup" "$work/keys/identity"; then pass "the restore drill passes"; sed 's/^/        /' "$work/drill.log"
else fail "the restore drill failed"; cat "$work/drill.log"; fi

if drill "$OTHER" "$backup" "$work/keys/identity"; then fail "the drill passed with the wrong content key"
else grep -q 'cannot be opened' "$work/drill.log" && pass "the wrong content key fails the drill" || { fail "failed for another reason"; cat "$work/drill.log"; }; fi

if drill "$SECRET" "$backup" "$work/keys/other"; then fail "the drill passed with the wrong identity"
else grep -q 'FAIL  decrypts and restores' "$work/drill.log" && pass "the wrong age identity cannot restore" || { fail "failed for another reason"; cat "$work/drill.log"; }; fi

# A restore that lost rows: the same file with a manifest that says one more user went in.
cp "$backup" "$work/short.dump.age"
sed "s/^count_users=.*/count_users=$((in_backup + 1))/" "$backup.manifest" >"$work/short.dump.age.manifest"
if drill "$SECRET" "$work/short.dump.age" "$work/keys/identity"; then fail "missing rows were not noticed"
else grep -q 'FAIL  row counts match the manifest' "$work/drill.log" && pass "missing rows fail the drill" || { fail "failed for another reason"; cat "$work/drill.log"; }; fi

cp "$backup" "$work/incomplete.dump.age"
sed '/^count_orders=/d' "$backup.manifest" >"$work/incomplete.dump.age.manifest"
if drill "$SECRET" "$work/incomplete.dump.age" "$work/keys/identity"; then fail "an incomplete manifest passed"
else grep -q 'FAIL  the manifest has all required row counts' "$work/drill.log" && pass "a missing count fails manifest validation" || { fail "failed for another reason"; cat "$work/drill.log"; }; fi

cp "$backup" "$work/damaged.dump.age"; cp "$backup.manifest" "$work/damaged.dump.age.manifest"
printf 'x' | dd of="$work/damaged.dump.age" bs=1 seek=500 conv=notrunc 2>/dev/null
if drill "$SECRET" "$work/damaged.dump.age" "$work/keys/identity"; then fail "a damaged file passed"
else grep -q 'FAIL  the file matches its checksum' "$work/drill.log" && pass "a damaged file is caught by its checksum" || { fail "failed for another reason"; cat "$work/drill.log"; }; fi

echo
if [ "$failed" = 0 ]; then echo "backup drill tests: all passed"; else echo "backup drill tests: $failed FAILED"; fi
exit "$failed"
