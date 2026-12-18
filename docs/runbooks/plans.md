# Plans and limits

What a creator may keep and do is set by their plan, which is a row of data. This is how to read it, change it, and
what is and is not enforced. The tables are in migration 0047.

## What is enforced today

| Limit (`plans.limits` key) | Where it is checked | What the person sees |
|---|---|---|
| `storage_bytes` | when an upload or a recording starts, and as each part of a recording arrives | `413 storage_quota_exceeded` |
| `videos` | when an upload or a recording starts, under the same lock as the bytes | `403 video_limit_reached` (names the plan and the number) |
| `workspace_people` | when a workspace invites someone and when an invitation is accepted | `409 workspace_full` |
| `watch_seconds_monthly` | nowhere: it is reported on the usage page, with alerts at 80% and 100%, and never enforced | an alert on `GET /v1/me/usage` |

A key a plan does not mention is not limited by the plan: storage falls back to `DEFAULT_STORAGE_QUOTA_BYTES`, videos
are uncapped, and a workspace holds up to 50 people. That is what `starter` says (nothing), so putting plans in changed
nothing for anyone.

An account's own `users.storage_quota_bytes` still wins over the plan's storage, in both directions.

**Limits stop new things only.** Nothing is deleted, hidden or interrupted because a creator is over a limit: a smaller
plan keeps every video and every member, and only the next upload or invitation is refused until they are back under.
A viewer playing a lesson, or a class under way, is never touched by any of this (there is no limit on playback or live
time yet, see below).

## Which plan a creator is on

`GET /v1/me/plan` says, and its `stage` says how far the creator's period has run. A creator is on `starter` unless a
row in `creator_subscriptions` counts:

| Status | Counts while |
|---|---|
| `trial` | `trial_ends_at` is in the future (no card needed); after that, `starter` at once |
| `active` | always, but the `stage` below applies once `period_end` has passed (no `period_end`: a pilot or staff account, always `current`) |
| `past_due` | the same as `active` |
| `canceled` | never: `starter` |

For `active` and `past_due` the stage comes from `period_end` against the clock, worked out when it is read (so it does
not depend on any job running on time):

| `stage` | When | What the creator can do |
|---|---|---|
| `current` | the period has not ended | everything the plan allows |
| `grace` | up to 7 days after `period_end` (`GRACE_DAYS`) | the same: the plan keeps working while a payment is chased |
| `restricted` | more than 7 days after | nothing new: storage, videos and workspace people are all 0 |

Restricted stops **adding** only, as for any limit: nothing is deleted or hidden, viewers keep playing, and recording a
payment (see `billing.md`) puts the creator back to `current` straight away. A workspace's size follows the plan of the
person who first owned it (earliest `joined_at`).

## Putting a creator on a plan (until there is a screen for it)

```sql
-- A pilot account, no end date:
insert into creator_subscriptions (user_id, plan_id, status)
values ('<user id>', 'internal', 'active')
on conflict (user_id) do update set plan_id = excluded.plan_id, status = excluded.status, period_end = null;

-- Change a limit for everyone on a plan (the database refuses a negative, fractional or non-number value):
update plans set limits = limits || '{"videos": 200}', updated_at = now() where id = 'internal';
```

Plans are read on every upload start, so a change applies at once; there is no cache to clear.

## Not built yet

- **Prices.** `price_paise_monthly` is empty on every plan, and there are no `pro` or `institute` rows. They need the
  cost model first: Day 49 measured search, sign-in and webhooks, not playback, which is the main cost. Numbers invented
  today would end up in a migration and on a page.
- **Enforcing delivery** (viewer-hours) and **live limits** (live hours, concurrent classes). Watch time is metered now
  (`billing.md`) and reported against `watch_seconds_monthly`, but nothing stops playback at the limit; the live service
  is a stub.
- **A trial that starts by itself** at sign-up, an admin screen to change plans, proration, and a way to pay or change
  plan from the page. Settings does show the plan and its stage (see `billing.md`).
- **Feature flags** (analytics, coupons, live, custom domain): `limits` accepts extra keys (the database allows them),
  and nothing reads them.
