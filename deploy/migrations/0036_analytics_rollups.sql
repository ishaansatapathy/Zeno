-- Server observations for course lessons. Session and viewer keys are purpose-scoped;
-- the aggregates outlive the playback session without retaining account details.
alter table lesson_progress add column analytics_session_id uuid;
alter table playback_events add column qoe_viewer_key bytea;

-- A session started on the preceding UTC date can emit events on the oldest retained
-- IST date. Retain that UTC partition so a full QoE rebuild has the same inputs.
create or replace function maintain_playback_event_partitions(today date) returns void
language plpgsql as $$
declare
    day_key date;
    name text;
begin
    perform pg_advisory_xact_lock(6246639512035);
    for offset_days in -1..7 loop
        day_key := today + offset_days;
        name := 'playback_events_' || to_char(day_key, 'YYYYMMDD');
        if to_regclass(name) is null then
            execute format('create table %I partition of playback_events for values from (%L) to (%L)',
                name, day_key, day_key + 1);
        end if;
    end loop;
    for name in
        select child.relname from pg_inherits i join pg_class child on child.oid=i.inhrelid
        where i.inhparent='playback_events'::regclass
          and child.relname ~ '^playback_events_[0-9]{8}$'
          and child.relname < ('playback_events_' || to_char(today - 90, 'YYYYMMDD'))
    loop
        execute format('drop table %I', name);
    end loop;
end;
$$;

create table lesson_analytics_samples (
    observed_at timestamptz not null default statement_timestamp(),
    lesson_id uuid not null,
    viewer_key bytea not null,
    is_view boolean not null default false,
    watch_seconds integer not null default 0 check (watch_seconds >= 0),
    is_completion boolean not null default false,
    coverage bit(100) not null default B'0'::bit(100)
) partition by range (observed_at);
create index lesson_analytics_samples_time on lesson_analytics_samples (observed_at);

create function maintain_lesson_sample_partitions(today date) returns void
language plpgsql as $$
declare
    day_key date;
    name text;
begin
    perform pg_advisory_xact_lock(6246639512036);
    for offset_days in -2..7 loop
        day_key := today + offset_days;
        name := 'lesson_analytics_samples_' || to_char(day_key, 'YYYYMMDD');
        if to_regclass(name) is null then
            execute format('create table %I partition of lesson_analytics_samples for values from (%L) to (%L)',
                name, to_char(day_key, 'YYYY-MM-DD') || ' 00:00:00+05:30',
                to_char(day_key + 1, 'YYYY-MM-DD') || ' 00:00:00+05:30');
        end if;
    end loop;
    for name in
        select child.relname from pg_inherits i join pg_class child on child.oid=i.inhrelid
        where i.inhparent='lesson_analytics_samples'::regclass
          and child.relname ~ '^lesson_analytics_samples_[0-9]{8}$'
          and child.relname < ('lesson_analytics_samples_' || to_char(today - 89, 'YYYYMMDD'))
    loop
        execute format('drop table %I', name);
    end loop;
end;
$$;
select maintain_lesson_sample_partitions((now() at time zone 'Asia/Kolkata')::date);

create table lesson_audience_daily (
    lesson_id uuid not null,
    day date not null,
    viewer_key bytea not null,
    coverage bit(100) not null,
    views bigint not null,
    watch_seconds bigint not null,
    completions bigint not null,
    primary key (lesson_id, day, viewer_key)
);
create index lesson_audience_daily_day on lesson_audience_daily(day);

create table lesson_stats_daily (
    lesson_id uuid not null,
    day date not null,
    views bigint not null,
    unique_viewers bigint not null,
    watch_seconds bigint not null,
    completions bigint not null,
    primary key (lesson_id, day)
);
create index lesson_stats_daily_day on lesson_stats_daily(day);

create table course_stats_daily (
    course_id uuid not null,
    day date not null,
    revenue_paise bigint not null,
    enrollments bigint not null,
    refunds bigint not null,
    refunded_paise bigint not null,
    primary key (course_id, day)
);
create index course_stats_daily_day on course_stats_daily(day);

create table playback_qoe_daily (
    day date not null,
    session_id uuid not null,
    viewer_key bytea not null,
    first_frame_ms integer,
    rebuffer_ms bigint not null,
    watch_ms bigint not null,
    primary key (day, session_id)
);

create table analytics_refresh_state (
    singleton boolean primary key check (singleton),
    through_day date not null,
    refreshed_at timestamptz not null
);

create index orders_analytics_paid on orders(paid_at) include(course_id, amount_paise)
    where paid_at is not null;
create index refunds_analytics_completed on refunds(completed_at) include(order_id, payment_id, amount_paise)
    where status = 'succeeded';
create index enrollments_analytics_created on enrollments(created_at) include(course_id);
