-- Plans and what each creator is on (Day 51).
--
-- A plan is data, not code: its limits can change with an `update`, no deploy. `limits` holds numbers the service
-- enforces, each optional (a plan that does not mention one leaves it at the service's own default):
--
--   storage_bytes      what the creator may keep (an account's own `users.storage_quota_bytes` still wins over it)
--   videos             how many videos they may have at once, counting the ones still being made
--   workspace_people   people (members and open invitations) in a workspace whose first owner is on this plan
--
-- Limits stop NEW things only. Nothing is ever deleted or cut off because a plan is smaller than what a creator already
-- has: someone who moves to a smaller plan keeps everything, and cannot add more until they are back under.
--
-- No prices are set. `price_paise_monthly` is NULL ("not for sale") until the cost model exists to price a plan from
-- (Day 49 measured search, sign-in and webhooks; it did not measure playback, the main cost). `assignable` is false
-- for a plan nobody should be put on yet.
create table plans (
    id text primary key check (id ~ '^[a-z][a-z0-9_]{1,31}$'),
    name text not null check (char_length(name) between 1 and 60),
    price_paise_monthly bigint check (price_paise_monthly is null or price_paise_monthly >= 0),
    limits jsonb not null default '{}'::jsonb check (jsonb_typeof(limits) = 'object'),
    assignable boolean not null default false,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    -- A limit that is present is a whole number of at least zero. A plan that broke this would lock people out of
    -- uploading, so the database refuses it instead of the service guessing what was meant.
    constraint plans_limits_are_whole_numbers check (
        not (limits @? '$.storage_bytes ? (@.type() <> "number" || @ < 0 || @ <> @.floor())')
        and not (limits @? '$.videos ? (@.type() <> "number" || @ < 0 || @ <> @.floor())')
        and not (limits @? '$.workspace_people ? (@.type() <> "number" || @ < 0 || @ <> @.floor())')
    )
);

create type subscription_status as enum ('trial', 'active', 'past_due', 'canceled');

-- Who is on what. A creator with no row, or whose row no longer counts, is on `starter`.
--   trial     counts until `trial_ends_at` (no card needed)
--   active    counts until `period_end` (no end = until changed, which is what a pilot account has)
--   past_due  counts the same as active: a late payment is not a reason to cut a creator off
--   canceled  does not count
create table creator_subscriptions (
    user_id uuid primary key references users(id) on delete cascade,
    plan_id text not null references plans(id),
    status subscription_status not null,
    trial_ends_at timestamptz,
    period_start timestamptz not null default now(),
    period_end timestamptz,
    created_at timestamptz not null default now(),
    updated_at timestamptz not null default now(),
    constraint trial_has_an_end check (status <> 'trial' or trial_ends_at is not null),
    constraint period_runs_forward check (period_end is null or period_end > period_start)
);

-- What `starter` leaves unsaid is what the service did before plans existed (DEFAULT_STORAGE_QUOTA_BYTES, no video
-- count, 50 people a workspace), so this migration changes nothing for anyone. `internal` is for pilots and staff.
insert into plans (id, name, limits, assignable) values
    ('starter', 'Starter', '{}', true),
    ('internal', 'Internal', '{"storage_bytes": 1125899906842624, "videos": 1000000, "workspace_people": 1000}', true);
