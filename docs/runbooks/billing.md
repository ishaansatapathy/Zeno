# Usage metering and creator billing

What Zeno counts per creator, how a creator is told, and how a payment is recorded and chased. The tables are in
migration 0048; plans and their limits are in `plans.md`.

Zeno takes **no card payments for its own plans yet**. A creator pays by transfer, staff record it, and the plan runs
until the date the payment covers. Everything below is built around that.

## What is metered

One row per creator, UTC day and metric in `usage_daily`. All four are rebuilt from the source tables, never counted
up as events happen, so a number can always be recomputed and cannot drift.

| Metric | Meaning | Source |
|---|---|---|
| `watch_seconds` | viewer-seconds watched on the creator's videos that day | `playback_events` of kind `watch_time` (milliseconds, divided by 1000), by the day of the session |
| `storage_bytes` | bytes kept **at the end of that day** | `videos` |
| `videos` | videos kept at the end of that day | `videos` |
| `transcode_media_seconds` | seconds of video put through transcoding that day | completed `transcode` and `transcode_rest` jobs, times the video's duration |

Things that are easy to read wrongly:

- **Storage and video counts are a level, not a flow.** Add two days of `storage_bytes` and you get nonsense; take the
  latest, or the peak (the usage page gives both).
- **Delivery is viewer-seconds, and bytes only as two bounds.** The usage page also says what the month's seconds could
  weigh (`delivery_estimate`): `at_lowest_quality_bytes` if every second had been 144p, `at_highest_quality_bytes` if
  every one had been 720p, each at that rendition's configured ceiling (248 and 2928 kbps, video plus audio). The player's
  choice of quality is not recorded, so the real figure is somewhere between, and about 12 times apart. Neither is a CDN
  figure: no cache misses, retries or abandoned segments are in it, so an invoice from the CDN will not match, and nothing
  here says what a viewer-second costs. The two bitrates live in `zeno_core::bitrate`, and a test in the worker fails if
  the encoder's ladder stops matching them.
- **Days are UTC**, whatever the creator's timezone.
- **Past days use today's status.** A video deleted since is not in a day it was kept on, and a job's "completed" is
  read as it is now.
- Playback events are kept about 90 days, so a day older than 85 cannot be rebuilt (see below).

## How the numbers are produced

`usage::rollup` runs every hour for yesterday and today. Each run rebuilds a whole day in one transaction: it deletes
that day's rows and inserts them again, under an advisory lock so two API instances cannot interleave. Running it again
changes nothing, and running it after a correction replaces the old number.

To rebuild one day by hand, call `usage::rollup::run_day(&db, day)` (there is no HTTP route for it). It refuses a day in
the future and a day more than `REBUILDABLE_DAYS` (85) ago, since the events behind it are gone and a rebuild would
write zeros over a real figure.

## What a creator sees: `GET /v1/me/usage?month=YYYY-MM`

Default is the current month. A malformed or unknown query is a 422.

- `daily`: the four metrics per day; `watch.total_seconds`; `transcode_media_seconds` for the month.
- `watch.projected_seconds`: where the month ends at this pace. Only for the current month, and only once three days have
  begun (from the 3rd), because one or two say too little. It is a straight-line extrapolation, nothing cleverer.
- `as_of`: when the daily rows were last rebuilt. The figures lag by up to an hour.
- `alerts`: `warning` from 80% and `limit` from 100% of the plan's limit, for `storage_bytes`, `videos` (both from what
  is kept **right now**, not from yesterday's row) and `watch_seconds` (the month so far, if the plan has
  `watch_seconds_monthly`). A limit of 0 alerts as soon as there is any use at all.

An alert is information. At 100% of storage or videos the next upload is refused (see `plans.md`); at 100% of watch
time **nothing happens**.

## Where a creator sees it

Settings has a **Plan** panel (name, limits, paid-until date, and a notice in the grace and restricted stages that says
nothing is removed and viewers keep watching) and a **Usage** panel (a month picker for the last six months, the
alerts, watched time, the data estimate with its caveat, what is kept, and a table of days that had any watching or
processing). `GET /v1/me/plan` gives `restricts_at`, so the page does not need to know how long the grace is. The page
cannot name a support address, because the API does not send one; it leaves that to the emails.

## Recording a payment

Admin only (support staff and creators get 403):

```
POST /v1/admin/creators/{creator id}/payments
{ "plan_id": "pro", "amount_paise": 99900, "reference": "UTR123456789",
  "paid_through": "2027-01-31T00:00:00Z", "reason": "monthly transfer received 4 Jan" }
```

Answers 204. In one transaction it:

- checks the plan exists and `assignable` is true;
- inserts a `creator_payments` row (method `manual`);
- makes the creator `active` on that plan with `period_end = paid_through`, keeping `period_start` if a period was
  still running;
- writes `billing.payment_recorded` to `admin_audit`, with the reason.

Refused: an amount below 0 or above 10^10 paise, a reference that is empty, over 120 characters, has a line break or a space at either end, a
`paid_through` in the past or more than 400 days ahead, a plan that does not exist or cannot be assigned (all 422); an
unknown creator (404); the same reference for the same creator again (409 `payment_already_recorded`, so a double
submit cannot extend a period twice).
An amount of 0 records a waived period. Amounts are paise, and nothing handles another currency.

There is no way to undo a payment from the API. A wrong one is corrected by recording the right `paid_through` with a
new reference; the wrong row stays as the record of what happened.

## When a payment is late

The stage is derived from `period_end` and the clock whenever the plan is read, so enforcement never waits for a job:

1. **Period over, up to 7 days: `grace`.** Nothing changes for the creator. They get one email, "Your Zeno <plan> plan
   needs a payment".
2. **More than 7 days: `restricted`.** Storage, videos and workspace people all become 0, so nothing new can be added.
   Existing videos, members and playback are untouched. They get one email, "New uploads on your Zeno <plan> plan are
   paused".
3. **A payment is recorded:** back to `current` at once. A later lapse is a new occasion and is emailed again.

`billing::dunning` runs hourly. It sends each email once per creator, stage and period (`billing_notices` has a primary
key on all three, so a rerun or a second instance cannot send twice), flips the stored status to `past_due`, and skips
erased accounts. The emails go through the outbox like every other mail.

Set `SUPPORT_EMAIL` (one address, checked at start-up) and they say "To pay, write to <address>." Unset, they say to reply
to the message or contact the Zeno team, which works only if whoever sends them reads the replies, and the job logs a
warning at start-up. No address is invented or defaulted; set one before relying on this.

A `canceled` subscription and an ended trial go to `starter` without a grace period.

## Not built

- Charging anyone: no Razorpay Subscriptions, no mandate, no retries. A payment exists only because staff typed it.
- Invoices or GST documents for Zeno's own fees. A `creator_payments` row is a record, not an invoice.
- A `suspended` state, and any step after `restricted` (nothing hides or removes a creator's content).
- Refunds, proration, currencies other than INR.
- A trial that starts by itself, and any way for a creator to pay or change plan from the page: the Plan and Usage
  panels in Settings only show things (see below), and say nothing about how to pay beyond the emails.
- Stopping playback at `watch_seconds_monthly`, live-class hours, measured delivery bytes, CDN reconciliation (the
  estimate above is only a bracket).
- Prices. `plans.price_paise_monthly` is still empty on every row; `amount_paise` is whatever staff were paid.
