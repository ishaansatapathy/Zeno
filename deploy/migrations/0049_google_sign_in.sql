-- Signing in with Google.
--
-- An account carries at most one Google identity, found by Google's own id for the person (`sub`) and never by the
-- email address: an address can change hands, the id cannot. The address Google reported last is kept only to show
-- in Settings which Google account is connected.
--
-- An account made with Google has no password: its `password_hash` is '', which no password can match (the marker
-- erasure already uses). Its person can set one later through the emailed reset link.
create table oauth_identities (
    user_id uuid not null references users(id) on delete cascade,
    provider text not null check (provider in ('google')),
    subject text not null check (char_length(subject) between 1 and 255),
    email text check (email is null or char_length(email) <= 254),
    created_at timestamptz not null default now(),
    last_used_at timestamptz not null default now(),
    primary key (provider, subject),
    unique (user_id, provider)
);

-- One sign-in on its way through Google: the state the browser's cookie has to match when it comes back, the PKCE
-- verifier and the nonce that tie Google's answer to this attempt, where to go afterwards, and, when someone signed in
-- connects Google from Settings, whose account it is for. Only a hash of the state is kept, so reading this table is
-- not enough to finish anyone's sign-in. Used once (deleted when it comes back) and gone after ten minutes.
create table oauth_sign_in_flows (
    state_hash bytea primary key check (octet_length(state_hash) = 32),
    provider text not null check (provider in ('google')),
    code_verifier text not null check (char_length(code_verifier) between 43 and 128),
    nonce text not null check (char_length(nonce) between 16 and 128),
    next_path text not null check (char_length(next_path) between 1 and 512),
    link_user_id uuid references users(id) on delete cascade,
    expires_at timestamptz not null
);
create index oauth_sign_in_flows_expiry on oauth_sign_in_flows (expires_at);

-- A Google identity with no account yet, waiting for its person to confirm their age and say what they will use Zeno
-- for. The browser holds the token; only its hash is here. Gone after fifteen minutes.
create table oauth_pending_signups (
    token_hash bytea primary key check (octet_length(token_hash) = 32),
    provider text not null check (provider in ('google')),
    subject text not null check (char_length(subject) between 1 and 255),
    email text not null check (char_length(email) <= 254),
    name text check (name is null or char_length(name) <= 80),
    next_path text not null check (char_length(next_path) between 1 and 512),
    expires_at timestamptz not null
);
create index oauth_pending_signups_expiry on oauth_pending_signups (expires_at);

-- An erased account keeps no way in. Erasure ends by turning the user row into a tombstone, so that is when its
-- identities, and any connection still on its way through Google, go.
create function forget_erased_sign_in() returns trigger language plpgsql as $$
begin
    delete from oauth_identities where user_id = new.id;
    delete from oauth_sign_in_flows where link_user_id = new.id;
    return new;
end;
$$;

create trigger forget_erased_sign_in after update of erased_at on users
    for each row when (old.erased_at is null and new.erased_at is not null)
    execute function forget_erased_sign_in();

-- And nothing connects Google to an account that is already erased.
create trigger live_oauth_identity_account before insert or update on oauth_identities
    for each row execute function require_live_account_reference('user_id');
create trigger live_oauth_flow_account before insert on oauth_sign_in_flows
    for each row execute function require_live_account_reference('link_user_id');
