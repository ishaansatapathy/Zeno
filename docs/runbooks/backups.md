# Backups and getting back after a loss

What is backed up, how to take and check a backup, how to restore, and what this does **not** protect against yet.
The commands assume the production stack (`containers.md`) and run from the repository root:

```sh
C="docker compose --env-file deploy/prod.env -f deploy/compose.prod.yml"
```

## What has to survive

| Thing | Lose it and | Where it is kept safe |
| --- | --- | --- |
| The database | accounts, courses, orders, the ledger and every video's wrapped key are gone | encrypted dumps (below) |
| `content_key_secret` (every version, if rotated) | **every video is unplayable, forever**, even with a perfect database | escrow, by hand (below) |
| The `age` private key | no backup can be opened | escrow, by hand (below) |
| Encrypted segments in object storage | the videos are gone; they can be made again only while the source file exists | the storage provider, **not yet versioned or replicated** |
| Object-storage and payment-provider keys, webhook secret | nothing is lost; issue new ones | the provider |
| Database passwords, token secrets, certificates | nothing is lost; `init-secrets.sh` makes new ones and people sign in again | not kept |
| Redis | see "Redis" below | not backed up |

## Escrow, once, before the first real user

1. On a machine that is **not** the server: `age-keygen -o zeno-backup.key`. The line `# public key: age1…` goes into
   `BACKUP_RECIPIENT` in `deploy/prod.env`. The file itself never goes to the server.
2. Store `zeno-backup.key` and `deploy/secrets/content_key_secret` in **two** independent places, for example a password
   manager and an encrypted USB stick (or paper) somewhere else. After a key rotation, store every version that a backup
   still in retention may need (`rotation.md`).
3. Prove the copies work by running the drill **with the escrowed copies**, not with the files on the server.

## Taking a backup

```sh
$C run --rm backup
```

It writes `zeno-<UTC time>.dump.age` and a `.manifest` into the `backups` volume, as a role that can read everything and
write nothing. The dump and the manifest's row counts come from the same snapshot, so they agree even while the
application is writing. It refuses to run without a recipient: there is no unencrypted mode. Backups older than
`BACKUP_KEEP_DAYS` are deleted; the maximum is 35, because the privacy schedule promises that a deleted account is gone
from backups by then.

Nothing schedules it. On the host, for example:

```cron
17 */6 * * * cd /srv/zeno && docker compose --env-file deploy/prod.env -f deploy/compose.prod.yml run --rm -T backup >> /var/log/zeno-backup.log 2>&1
```

**A backup on the same disk as the database is not a backup.** Nothing copies it off the host; do that after each run,
to an account the server's own credentials cannot delete from. To get the files out of the volume:

```sh
$C run --rm -T --no-deps --entrypoint tar backup -C /backups -cf - . > zeno-backups.tar
```

`backups/last-success` holds the time of the last run that finished. No alert watches it yet: someone has to.

## The monthly drill

On a machine with Docker, the three images (`zeno/api`, `zeno/worker`, `zeno/backup`), a copied backup with its
manifest, and the escrowed keys:

```sh
CONTENT_KEY_SECRET="$(cat content_key_secret)" deploy/backup/restore-drill.sh zeno-….dump.age zeno-backup.key
```

It restores into a throw-away database on a private network and checks: the file's checksum; that it decrypts and
restores without an error; that the current migrations apply on top; that row counts equal the manifest's; that the
ledger agrees with itself; and that **every** video key opens with the escrowed secret. It prints the time each step
took. The copy holds real people's data: run it somewhere you would trust with them, and delete the downloaded files
afterwards. With a rotated keyring, give `CONTENT_KEY_SECRETS` and `CONTENT_KEY_ACTIVE` instead.

It does not look at object storage and does not play a video.

## Restoring for real

On a new or wiped host, with the repository at the release that was running (or newer), and `deploy/prod.env` filled in:

1. **First** put the escrowed `content_key_secret` into `deploy/secrets/`. Then run `deploy/scripts/init-secrets.sh`,
   which never overwrites: it makes the passwords and certificates around it. Add the storage and payment keys.
2. Start only the database: `$C up -d --wait postgres`.
3. Put the backups into the volume: `$C run --rm -T --no-deps --entrypoint tar backup -C /backups -xf - < zeno-backups.tar`
4. Restore, with the private key on standard input so it is not written to the server:

   ```sh
   $C run --rm -T restore zeno-….dump.age < zeno-backup.key
   ```

   Run it from your own machine over SSH, so the key file stays there. It refuses a database that already has tables, and
   restores in one transaction.
5. Start everything **except** the front door, so nothing is public yet: `$C up -d --wait api keyserver worker web`.
6. Do the two things below.
7. Open the door: `$C up -d`. Play a video. Take a backup.

`deploy/scripts/smoke.sh` rehearses steps 2 to 4 and 7 in CI (without the playback): it deletes the database volume and
the backups volume, puts a copy of the backups back, restores, and checks that the stack comes up with the old data and
that the application role can read and write.

### Before opening: time has gone backwards

Everything after the backup was taken is gone, **including things people took away**:

- **Erased accounts come back.** A completed deletion must be done again. If the old database can still be read, list
  them there: `select user_id from account_erasures where erased_at > '<time of the backup>';`. Then, in the restored one:

  ```sql
  insert into account_erasures(user_id, due_at)
    select id, now() from users where id in ('…')
  on conflict (user_id) do update set due_at = now(), retry_at = now(), token_hash = null, token_expires_at = null;
  ```

  The API performs them. Wait until `erased_at` is set before opening. If the old database is lost, **there is no record
  of them anywhere else** (see below); say so to the people who need to know.
- **Revoked sessions come back.** `update sessions set revoked_at = now() where revoked_at is null;` signs everyone out.
- **Revoked share links, suspensions, removed enrolments and changed passwords come back.** Reapply what you can find in
  the old database or the audit trail.
- **Payments taken since the backup have no order here.** Compare the provider's dashboard with `orders` from the backup
  time onwards and settle each by hand (`payments.md`); reconciliation only asks about orders the database knows.
- **Videos:** uploads since the backup are files with no row; recordings purged since then are rows with no files.

## Redis

Not backed up. It writes an append-only file, so a restart loses nothing. If its volume is lost: rate limits and login
lockouts start from zero; view counts not yet written to Postgres are gone. A revoked session stays revoked, because the
database is checked too.

## What this does not do yet

- **No point-in-time recovery.** There is no WAL archiving, so you lose everything since the last dump: with the cron line
  above, up to 6 hours. The plan's target (at most 15 minutes) is not met.
- **No measured recovery time.** The only timing is on a made-up database of a few hundred rows (the drill took about
  30 s, most of it starting a database and restoring). It says nothing about a real one.
- **No off-host copy, no second provider**, and no check that one exists.
- **No versioning or replication of object storage.**
- **No alert** for a missing backup or a skipped drill.
- **No record of erasures outside the database**, so a total loss cannot replay the ones since the last dump.
- **The drill does not play a canary video.**
- Escrow is a procedure on this page; nothing verifies that anyone did it.
