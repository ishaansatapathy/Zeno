# Institute accounts: what moving ownership to an organisation touches

Day 53 plans to move ownership of courses, videos and money from one person (`creator_id`, `owner_id`) to an
organisation, behind one `can_manage(user, resource)` function. **Nothing of that is built.** This is the audit that
decides whether the plan's shape is right, written on 20 Dec 2026 before any migration, so the migration is designed
from what the code does and not from what the plan assumed.

How the numbers were got: `grep` over `crates/api/src` and a parse of `deploy/migrations/*.sql` (not a live database,
so a column added in an unusual way could be missing). Counts are mentions, not reviewed one by one; where a number is
a guess it says so.

## Which tables are owned by a person

| Table | Column | Kind |
|---|---|---|
| `courses` | `creator_id` | content |
| `videos` | `owner_id` | content |
| `recordings` | `owner_id` | content |
| `coupons` | `creator_id` | content-adjacent (a course's price lever) |
| `ledger_entries` | `creator_id` | **money** |
| `payouts` | `creator_id` | **money** |
| `ledger_adjustments` | `creator_id` (and `created_by`, the staff member) | **money** |
| `usage_daily` | `owner_id` | Day 52 |

Also keyed on one person, from Days 51 and 52, and so also in scope: `creator_subscriptions` (primary key `user_id`),
`creator_payments`, `billing_notices`, the per-account lock in `quota`, and a workspace's size, which follows the plan
of "the person who first owned it". With organisations a **plan and a payment belong to the organisation**, so these
change too, not only the content tables.

## Where ownership is decided in the code

- **11 direct comparisons** that decide access (12 in all; `workspaces/dto.rs:172` only sets a `mine` flag), in 8 files: `coupons/service.rs:232`,
  `enrollments/service.rs:31`, `orders/service.rs:400`, `payouts/service.rs:96`, `playback/service.rs:297`,
  `recordings/service.rs:50` and `:101`, `refunds/service.rs:74`, `videos/service.rs:74`, `:287` and `:384`.
- **About 35 SQL filters** of the form `where ... creator_id = $1` or `owner_id = $1` (counted by a pattern, so
  approximate). These are the ones the plan's "one function" does not reach: a Rust function cannot sit inside a
  `where` clause.
- About 250 raw mentions of the column names in total (244 lines, usage rollup included), most of them inserts, selects and DTO fields that are not
  access decisions. The plan's "80 call sites" is therefore neither the number of checks (about 46) nor of mentions.

## What this changes in the plan

1. **`can_manage` has to exist twice.** The 11 Rust comparisons can call a function. The ~35 SQL filters need the same
   rule inside a query. Two ways, undecided: a SQL function `can_manage(user, owner)` that both sides call (one rule,
   one place, but a function in the database), or Rust looks up the caller's organisations once and binds them as
   `owner_id = any($1)` (no database function, but every query has to be changed to take a list). Either way the
   authorisation matrix test (`crates/api/tests/authz_matrix.rs`) is the safety net, and needs an organisation actor
   added for each row before any query changes.
2. **Money is the risky part.** Three tables hold earnings, payouts and adjustments, and there is a ledger integrity
   check (`ledger/integrity.rs`). Moving them to an organisation has to keep that check true. Not yet read in enough
   detail to say how; it should be read first, and money moved last, behind its own migration.
3. **Expand, then contract, as planned, but in this order:** content tables first (nullable `owner_org_id`, filled
   from a personal organisation per creator), then the checks, then plans and billing, and money last. Each step has to
   leave the previous release working, because the API and the database are not deployed at the same instant.
4. **Day 51 and 52 need to be revisited, not just extended.** `GET /v1/me/plan`, the usage rollup, payments and the
   dunning emails all assume one person. An organisation member who is not an owner must not see billing, and an email
   about a late payment goes to the owners.

## What was not checked

- Whether each of the ~35 SQL filters is an access decision or a plain lookup.
- `playback`, `analytics`, `comments` and `enrollments` rules that reach a video's owner through a join, which a
  `grep` on the column name does not show.
- The extension and the editing Studio's use of ownership (they talk to the same API, but were not read).
- How the key server decides who may fetch a key (it checks a playback token, not ownership, but this was not
  re-read for this note).

## Next step

Read `ledger/integrity.rs` and the ledger posting code, add an organisation actor to the authorisation matrix with
the expected answers written first, and only then write migration 0049. Do not start from the migration.
