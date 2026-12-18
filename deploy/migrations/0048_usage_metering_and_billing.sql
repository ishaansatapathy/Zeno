-- Usage metering and creator billing (Day 52).
--
-- usage_daily: one number per creator, day and metric, computed from the tables that hold the raw facts. It is a
-- cache, not a source: the whole day is deleted and rebuilt by one transaction, so running it twice, late, or after a
-- fix gives the same rows, and every number can be re-derived from the rows it came from.
--
--   watch_seconds            viewer-seconds on the creator's videos: the `watch_time` events (milliseconds) of sessions that
--                            STARTED on this UTC day, which is how playback_events is partitioned. A session that crosses
--                            midnight is counted wholly on the day it began.
--   storage_bytes, videos    what the creator kept at the END of the day (UTC): videos made before then and not deleted
--                            by then, not failed (a video's status today is used: its past statuses are not recorded)
--   transcode_media_seconds  the length of the media in each transcode job that finished this day. A video encoded in two
--                            jobs (`transcode`, then `transcode_rest`, which make different renditions) counts twice.
--
-- Raw playback events are kept for about 90 days, so a day older than that cannot be rebuilt and the code refuses to
-- try (it would replace a real number with zero).
create table usage_daily (
    owner_id uuid not null references users(id) on delete cascade,
    day date not null,
    metric text not null check (metric in ('watch_seconds', 'storage_bytes', 'videos', 'transcode_media_seconds')),
    quantity bigint not null check (quantity >= 0),
    computed_at timestamptz not null default now(),
    primary key (owner_id, day, metric)
);
create index usage_daily_by_day on usage_daily (day);

-- `watch_seconds_monthly` joins the limits a plan may carry. It is only reported (alerts at 80% and 100% of it),
-- never enforced: stopping a viewer's lesson because the creator is over a number would be cutting off a person who did
-- nothing wrong.
alter table plans drop constraint plans_limits_are_whole_numbers;
alter table plans add constraint plans_limits_are_whole_numbers check (
    not (limits @? '$.storage_bytes ? (@.type() <> "number" || @ < 0 || @ <> @.floor())')
    and not (limits @? '$.videos ? (@.type() <> "number" || @ < 0 || @ <> @.floor())')
    and not (limits @? '$.workspace_people ? (@.type() <> "number" || @ < 0 || @ <> @.floor())')
    and not (limits @? '$.watch_seconds_monthly ? (@.type() <> "number" || @ < 0 || @ <> @.floor())')
);

-- Money received from a creator for a plan, recorded by staff. No payment provider is connected for creators yet, so this
-- is the whole of "billing" today: a payment moves the paid-through date, and a date that passes starts the dunning
-- schedule (see docs/runbooks/billing.md). Append-only in spirit: a wrong entry is answered with a corrected one.
create table creator_payments (
    id uuid primary key default gen_random_uuid(),
    user_id uuid not null references users(id),
    plan_id text not null references plans(id),
    amount_paise bigint not null check (amount_paise >= 0),
    method text not null check (method in ('manual')),
    -- The receipt, transfer or bank reference. Recording the same one twice is refused, so a retry cannot pay twice.
    reference text not null check (char_length(reference) between 1 and 120),
    paid_through timestamptz not null,
    recorded_by uuid not null references users(id),
    created_at timestamptz not null default now(),
    unique (user_id, reference)
);
create index creator_payments_by_user on creator_payments (user_id, created_at desc);

-- Which dunning emails a creator has been sent, so the job can run as often as it likes and say each thing once. The
-- period end is part of the key: a payment moves it, and the next lapse is a new occasion.
create table billing_notices (
    user_id uuid not null references users(id) on delete cascade,
    kind text not null check (kind in ('payment_due', 'access_restricted')),
    period_end timestamptz not null,
    created_at timestamptz not null default now(),
    primary key (user_id, kind, period_end)
);
