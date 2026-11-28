alter type user_role add value if not exists 'support';

alter table users add column suspended_at timestamptz,
    add column suspension_kind text,
    add constraint users_suspension_check check (
        (suspended_at is null and suspension_kind is null)
        or (suspended_at is not null and suspension_kind in ('suspended','banned') and suspension_kind is not null)
    );

create table admin_audit (
    id uuid primary key default gen_random_uuid(),
    actor_id uuid not null references users(id),
    action text not null,
    target text not null,
    reason text not null check (char_length(reason) between 1 and 300),
    created_at timestamptz not null default now()
);
create index admin_audit_page on admin_audit(created_at desc,id desc);
create index admin_audit_verification on admin_audit(target,created_at desc)
    where action='user.resend_verification';

create function refuse_admin_audit_change() returns trigger language plpgsql as $$
begin
    raise exception 'admin audit records are append-only';
end;
$$;
create trigger admin_audit_append_only before update or delete or truncate on admin_audit
    for each statement execute function refuse_admin_audit_change();

create table admin_account_views (
    id uuid primary key default gen_random_uuid(),
    actor_id uuid not null references users(id),
    actor_session_id uuid not null references sessions(id) on delete cascade,
    user_id uuid not null references users(id),
    expires_at timestamptz not null,
    closed_at timestamptz
);
create index admin_account_views_expiry on admin_account_views(expires_at);

create table flags (
    key text primary key check (key ~ '^[a-z][a-z0-9_]{1,63}$'),
    enabled boolean not null,
    changed_by uuid not null references users(id),
    updated_at timestamptz not null default now()
);

-- Preserve the existing access policy and place the account gate in front of it for both
-- API playlist checks and keyserver authorisation. Public recording links are anonymous.
alter function video_access_state(uuid,uuid) rename to eligible_video_access_state;
create function video_access_state(p_user_id uuid,p_video_id uuid)
returns text language sql stable security invoker set search_path = public as $$
    select case
        when exists (select 1 from users where id=p_user_id and suspended_at is not null)
            then 'access_revoked'
        else eligible_video_access_state(p_user_id,p_video_id)
    end
$$;
