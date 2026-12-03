alter table users add column erased_at timestamptz;
alter table users add constraint erased_accounts_are_disabled check (
    erased_at is null or (
        email is null and phone is null and email_verified_at is null and
        name = 'Deleted account' and password_hash = '' and suspended_at is not null
    )
);

create table account_erasure_holds (
    user_id uuid primary key references users(id),
    placed_at timestamptz not null default now()
);

create table account_erasures (
    user_id uuid primary key references users(id),
    token_hash bytea,
    token_expires_at timestamptz,
    due_at timestamptz,
    erased_at timestamptz,
    completed_at timestamptz,
    blocker text,
    retry_at timestamptz not null default now(),
    check ((token_hash is null) = (token_expires_at is null)),
    check (token_hash is null or octet_length(token_hash) = 32),
    check (due_at is null or token_hash is null),
    check (erased_at is null or due_at is not null),
    check (completed_at is null or erased_at is not null)
);
create index account_erasures_due on account_erasures (retry_at, due_at, user_id)
    where completed_at is null and due_at is not null;

-- Storage survives database transactions. Keep the retry inventory until each action succeeds.
create table account_erasure_objects (
    id bigint generated always as identity primary key,
    user_id uuid not null references account_erasures(user_id),
    object_key text not null,
    action text not null check (action in ('object','prefix','multipart')),
    upload_id text not null default '',
    retry_at timestamptz not null default now(),
    check ((action = 'multipart') = (upload_id <> '')),
    unique(user_id, action, object_key, upload_id)
);
create index account_erasure_objects_due on account_erasure_objects (retry_at, id);

-- A request authenticated just before erasure must not recreate private rows after it.
-- The retained user ID still anchors immutable financial and operational records.
create function require_live_account_reference() returns trigger language plpgsql as $$
declare
    account uuid := (to_jsonb(new)->>tg_argv[0])::uuid;
    erased timestamptz;
begin
    if account is null then return new; end if;
    select erased_at into erased from users where id=account for key share;
    if erased is not null then
        raise exception 'account has been erased' using errcode='23514';
    end if;
    return new;
end;
$$;

create trigger live_recording_owner before insert or update on recordings
    for each row execute function require_live_account_reference('owner_id');
create trigger live_video_owner before insert or update on videos
    for each row execute function require_live_account_reference('owner_id');
create trigger live_creator_profile before insert or update on creator_profiles
    for each row execute function require_live_account_reference('user_id');
create trigger live_course_creator before insert or update on courses
    for each row execute function require_live_account_reference('creator_id');
create trigger live_comment_author before insert or update on recording_comments
    for each row execute function require_live_account_reference('author_id');
create trigger live_workspace_member before insert or update on workspace_members
    for each row execute function require_live_account_reference('user_id');
create trigger live_playback_viewer before insert on playback_sessions
    for each row execute function require_live_account_reference('user_id');
create trigger live_lesson_progress before insert or update on lesson_progress
    for each row execute function require_live_account_reference('user_id');
create trigger live_auth_audit_account before insert on auth_events
    for each row execute function require_live_account_reference('user_id');
create trigger live_enrollment_account before insert on enrollments
    for each row execute function require_live_account_reference('user_id');
create trigger live_order_account before insert on orders
    for each row execute function require_live_account_reference('user_id');
create trigger live_export_account before insert on account_exports
    for each row execute function require_live_account_reference('user_id');
create trigger live_consent_account before insert on consents
    for each row execute function require_live_account_reference('user_id');
create trigger live_hold_account before insert on account_erasure_holds
    for each row execute function require_live_account_reference('user_id');

create function require_live_course_creator() returns trigger language plpgsql as $$
declare
    erased timestamptz;
begin
    select u.erased_at into erased from courses c join users u on u.id=c.creator_id
        where c.id=new.course_id for key share of u;
    if erased is not null then
        raise exception 'course creator account has been erased' using errcode='23514';
    end if;
    return new;
end;
$$;

create trigger live_checkout_creator before insert on orders
    for each row execute function require_live_course_creator();
create trigger live_enrollment_creator before insert on enrollments
    for each row execute function require_live_course_creator();
create trigger live_invite_creator before insert on course_invites
    for each row execute function require_live_course_creator();
create trigger live_payout_creator before insert on payouts
    for each row execute function require_live_account_reference('creator_id');

-- A late provider event can still settle a payment. Keep normalized evidence and discard the
-- buyer's raw contact data once their account has become a tombstone.
create function redact_erased_buyer_payload() returns trigger language plpgsql as $$
declare
    erased timestamptz;
begin
    select u.erased_at into erased from orders o join users u on u.id=o.user_id
        where o.id=new.order_id for key share of u;
    if erased is not null then
        if tg_table_name='payments' then new.raw_event='{}'::jsonb;
        else new.payload='{}'::jsonb;
        end if;
    end if;
    return new;
end;
$$;

create trigger redact_erased_payment before insert or update of raw_event,order_id on payments
    for each row execute function redact_erased_buyer_payload();
create trigger redact_erased_webhook before insert or update of payload,order_id on webhook_events
    for each row execute function redact_erased_buyer_payload();

-- Check again at execution time. During grace the account continues working normally.
create function account_erasure_blocker(target_account uuid) returns text
language sql stable as $$
    select case
        when exists(select 1 from account_erasure_holds where user_id=target_account)
            then 'erasure_on_hold'
        when exists(select 1 from users where id=target_account and role in ('admin','support'))
            then 'staff_account'
        when exists(select 1 from workspace_members m join workspaces w on w.id=m.workspace_id
                    where m.user_id=target_account and m.role='owner' and w.deleted_at is null)
            then 'workspace_ownership'
        when exists(select 1 from enrollments e join courses c on c.id=e.course_id
                    where c.creator_id=target_account and e.user_id<>target_account and e.revoked_at is null
                    and (e.expires_at is null or e.expires_at>now())
                    and (c.deleted_at is null or c.deleted_at>now()-interval '30 days'))
            then 'active_students'
        when exists(select 1 from live_sessions s join courses c on c.id=s.course_id
                    where c.creator_id=target_account and s.state<>'ended')
            then 'scheduled_classes'
        when exists(select 1 from lessons l join courses c on c.id=l.course_id join videos v on v.id=l.video_id
                    where v.owner_id=target_account and c.creator_id<>target_account and l.deleted_at is null
                      and c.deleted_at is null)
            then 'shared_course_media'
        when exists(select 1 from orders o join courses c on c.id=o.course_id
                    where (o.user_id=target_account or c.creator_id=target_account) and o.status in ('created','pending'))
            then 'open_orders'
        when exists(select 1 from refunds r join orders o on o.id=r.order_id join courses c on c.id=o.course_id
                    where (o.user_id=target_account or c.creator_id=target_account) and r.status in ('requested','processing'))
            then 'open_refunds'
        when exists(select 1 from payouts where creator_id=target_account and status='requested')
             or coalesce((select sum(amount_paise) from ledger_entries where creator_id=target_account),0)<>0
            then 'unsettled_balance'
        when exists(select 1 from videos where owner_id=target_account and deleted_at is null and status in ('uploading','processing'))
             or exists(select 1 from jobs j join videos v on v.id::text=j.payload->>'video_id'
                        where v.owner_id=target_account and j.completed_at is null and j.failed_at is null)
            then 'media_processing'
    end
$$;

create function erase_account_data(target_account uuid) returns void language plpgsql as $$
declare
    old_address text;
    anonymous_seed uuid := gen_random_uuid();
begin
    if not exists(select 1 from account_erasures where user_id=target_account
                  and erased_at is null and due_at<=clock_timestamp()) then
        raise exception 'erasure request is not due';
    end if;
    select email into old_address from users where id=target_account;

    insert into account_erasure_objects(user_id,action,object_key,upload_id)
        select target_account,'multipart',source_key,upload_id from videos
        where owner_id=target_account and upload_id is not null and upload_id<>''
    on conflict do nothing;
    insert into account_erasure_objects(user_id,action,object_key)
        select target_account,action,object_key from (
            select 'object' as action, source_key as object_key from videos where owner_id=target_account
            union all select 'prefix','videos/'||id::text||'/' from videos where owner_id=target_account
            union all select 'prefix','images/courses/'||id::text||'/' from courses where creator_id=target_account
            union all select 'prefix','images/avatars/'||target_account::text||'/'
            union all select 'object','private/exports/'||id::text||'.json' from account_exports where user_id=target_account
        ) keys
    on conflict do nothing;

    -- Finish in-flight heartbeats before changing their analytics and dropping their sessions.
    perform id from playback_sessions where user_id=target_account
        or video_id in (select id from videos where owner_id=target_account) for update;
    -- Disconnect analytics from the known account hash while keeping aggregate counts.
    update lesson_analytics_samples s set viewer_key=sha256(convert_to('anonymous:'||l.course_id::text||':'||anonymous_seed::text,'UTF8'))
        from lessons l where l.id=s.lesson_id
        and s.viewer_key=sha256(convert_to('course:'||l.course_id::text||':'||target_account::text,'UTF8'));
    update lesson_audience_daily a set viewer_key=sha256(convert_to('anonymous:'||l.course_id::text||':'||anonymous_seed::text,'UTF8'))
        from lessons l where l.id=a.lesson_id
        and a.viewer_key=sha256(convert_to('course:'||l.course_id::text||':'||target_account::text,'UTF8'));
    update playback_events set qoe_viewer_key=sha256(convert_to('anonymous-qoe:'||anonymous_seed::text,'UTF8'))
        where qoe_viewer_key=sha256(convert_to('qoe-account:'||target_account::text,'UTF8'))
           or session_id in (select id from playback_sessions where user_id=target_account);
    update playback_qoe_daily set viewer_key=sha256(convert_to('anonymous-qoe:'||anonymous_seed::text,'UTF8'))
        where viewer_key=sha256(convert_to('qoe-account:'||target_account::text,'UTF8'))
           or session_id in (select id from playback_sessions where user_id=target_account);

    delete from account_exports where user_id=target_account;
    delete from consents where user_id=target_account;
    delete from auth_tokens where user_id=target_account;
    delete from auth_events where user_id=target_account or email_hash=sha256(convert_to(old_address,'UTF8'));
    delete from email_outbox where to_address=old_address;
    delete from admin_account_views where actor_id=target_account or user_id=target_account;
    delete from sessions where user_id=target_account;
    delete from playback_sessions where user_id=target_account
        or video_id in (select id from videos where owner_id=target_account);
    delete from lesson_progress where user_id=target_account;
    delete from enrollments where user_id=target_account;
    update enrollment_events set actor_id=null,reason=null where actor_id=target_account;
    update enrollments set granted_by=null where granted_by=target_account;
    update enrollments set revoked_by=null,revoke_reason='Account removed' where revoked_by=target_account;
    delete from course_invites where email=old_address or granted_by=target_account
        or course_id in (select id from courses where creator_id=target_account);
    delete from workspace_invites where email=old_address or invited_by=target_account;
    delete from workspace_members where user_id=target_account;
    delete from recording_comments where author_id=target_account;
    delete from recordings where owner_id=target_account;
    delete from creator_profiles where user_id=target_account;
    delete from video_keys where video_id in (select id from videos where owner_id=target_account);
    delete from jobs where payload->>'video_id' in (select id::text from videos where owner_id=target_account);
    update payments set raw_event='{}' where order_id in (select id from orders where user_id=target_account);
    update webhook_events set payload='{}' where order_id in (select id from orders where user_id=target_account);
    update refunds set requested_by=null,reason=null where requested_by=target_account;
    update refunds set decided_by=null,decision_note=case when status='declined' then 'Account removed' end
        where decided_by=target_account;

    update lessons set title='Deleted lesson',description='',is_free_preview=false
        where course_id in (select id from courses where creator_id=target_account);
    update courses set title='Deleted course',description='',short_description='',language=null,
        thumbnail_key=null,slug='erased-'||id::text,status='draft',deleted_at=coalesce(deleted_at,now()),
        version=version+1,updated_at=now()
        where creator_id=target_account;
    update videos set title='',original_filename='deleted',source_key='erased/'||id::text,
        upload_id=null,renditions='[]',key_ref=null,deleted_at=coalesce(deleted_at,now()),
        storage_purged_at=now(),updated_at=now()
        where owner_id=target_account;

    -- Financial foreign keys and immutable journal references continue to point to the tombstone.
    update users set name='Deleted account',email=null,phone=null,password_hash='',email_verified_at=null,
        suspended_at=coalesce(suspended_at,now()),suspension_kind='banned',erased_at=now(),updated_at=now()
        where id=target_account;
end;
$$;
