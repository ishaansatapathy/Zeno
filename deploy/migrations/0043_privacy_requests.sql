-- The latest event is the current choice. Earlier notice acknowledgements and withdrawals
-- remain auditable until the account is erased.
create table consents (
    id bigint generated always as identity primary key,
    user_id uuid not null references users(id) on delete cascade,
    privacy_version text not null,
    terms_version text not null,
    analytics boolean not null,
    marketing_email boolean not null,
    ip_hash bytea check (ip_hash is null or octet_length(ip_hash) = 32),
    recorded_at timestamptz not null default clock_timestamp()
);
create index consents_latest on consents (user_id, id desc);

-- The row owns one private object key throughout retries, including a crash between the
-- object upload and database commit. The sweeper removes that key before freeing the row.
create table account_exports (
    user_id uuid primary key references users(id),
    id uuid not null unique default uuid_generate_v4(),
    requested_at timestamptz not null default clock_timestamp(),
    expires_at timestamptz not null default (clock_timestamp() + interval '7 days'),
    next_attempt_at timestamptz not null default clock_timestamp(),
    attempts integer not null default 0 check (attempts >= 0),
    ready_at timestamptz,
    failed_at timestamptz,
    check (ready_at is null or failed_at is null),
    check (expires_at > requested_at)
);
create index account_exports_due on account_exports (next_attempt_at, id)
    where ready_at is null and failed_at is null;
create index account_exports_expiry on account_exports (expires_at, id);
