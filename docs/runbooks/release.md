# Releasing Zeno

How a change gets from a commit to running software, how to undo it, and which parts of that are real today. The stack
itself is described in `containers.md`.

## What exists today

On every push to `main` and every pull request (`.github/workflows/ci.yml`):

| Job | What it proves |
| --- | --- |
| `rust` | format, clippy with warnings denied, the whole Rust suite against real Postgres, Redis, MinIO and ffmpeg, the OpenAPI document matches the code, and the migration lint below |
| `web` | type check, unit tests, the generated API types match `docs/openapi.json` |
| `e2e` | the browser suite against a real API, worker and key server |
| `extension` | the extension's unit and browser tests |
| `audit` | `cargo audit` (two ignores, each with its reason in `.cargo/audit.toml`), and `cargo deny check licenses bans sources` (`deny.toml`: an allow-list of licences, no OpenSSL or native-tls, crates.io only) |
| `secrets` | every commit in the history is scanned for secrets (gitleaks, image pinned by digest); the few public or made-up values it must accept are in `.gitleaks.toml`, each with its reason |
| `containers` | builds every image, starts the production stack with the trial overrides, runs `deploy/scripts/smoke.sh` (which includes losing the database and restoring it) and `deploy/backup/test-drill.sh`, then scans each image (Trivy, fixable HIGH and CRITICAL; one dated ignore in `.trivyignore`) |

**Migration lint** (`rust` job): from migration 0010 on, a migration may not contain `drop table`, `drop column`, `rename
table` or `rename column`. Two migrations that prune event partitions are exempt by file name (0035, 0036). It does not yet
flag `not null` without a default; a reviewer must.

## The rules that make rollback possible

A release can be undone by starting the previous images only if the previous binaries still work on the new schema. So:

1. **Migrations only add.** New nullable columns, new tables, new indexes, new functions. Nothing the old code reads is
   removed or renamed in the same release.
2. **A column the code stops using is dropped at least one release later**, in its own migration, after a person has
   checked that no running binary reads it. (The lint refuses `drop column`, so this takes a deliberate exemption; that
   friction is the point.)
3. **A new `not null` column has a default**, or is added nullable, backfilled, and made `not null` a release later.
4. **Migrations run before the new containers**, as a separate one-shot step (`migrate` in `compose.prod.yml`, which runs
   `api --migrate` as the role that owns the schema). If it fails, nothing else starts and the old containers keep running.
5. **Migrations are applied in a transaction each** (sqlx's migrator does this and records the version), so a failure
   halfway leaves the previous version intact. Statements that cannot run in a transaction (`create index concurrently`)
   need their own migration and a note.

## The intended flow

1. A pull request or a push to `main` runs the jobs above.
2. On `main`, images are built and pushed to the registry, tagged with the commit (`ZENO_IMAGE_PREFIX`, `ZENO_VERSION`).
3. Staging is updated to that tag: `docker compose up -d` runs `migrate`, then the services. The smoke test runs against it.
4. A person tags `vX.Y.Z` on a commit that has been healthy on staging.
5. Production is updated to that tag after a manual approval, the same way.

## Rolling back

1. Set `ZENO_VERSION` to the previous tag and run `docker compose up -d`. `migrate` finds nothing to apply; the old
   binaries run on the new schema because of rules 1 to 3.
2. If the bad release also applied a migration the old code cannot live with (a rule was broken), do not edit the schema by
   hand. Restore from backup (`backups.md`) or write a forward migration that undoes it, and treat the broken rule as the bug.
3. Secrets and the database are not part of an image rollback. A rotated secret stays rotated (`rotation.md`).

## A hotfix

Branch from the tag that is in production, fix, run the same jobs, tag `vX.Y.(Z+1)`, deploy as above. Do not skip the
migration rules because it is urgent: they are what makes the next rollback safe.

## Two deploys at once

Only one deploy may run per environment. Until there is automation, that is a person's responsibility (say so in the team
channel before starting). When the deploy job exists it takes a lock (a GitHub environment with a concurrency group) so a
second run waits.

## Branch protection (when more than one person pushes)

Require the `rust`, `web`, `e2e`, `extension`, `audit`, `secrets` and `containers` checks; require branches to be up to date; linear
history; no force-push to `main`; tags matching `v*` restricted to the maintainers.

## Not done

Everything after step 1 of "the intended flow" is not built: there is no registry, no staging host (Day 45), no deploy job,
no approval gate, and nothing here has been rehearsed. Also not done: duplicate-crate enforcement (`cargo deny` only warns
about duplicates), `npm audit` in CI, an SBOM, a coverage report, a lint for `not null` without a default, a quarantine process for flaky
tests (today a flaky test is fixed or deleted, never re-run until green), and a check that secrets do not appear in CI logs
beyond GitHub's own masking.
