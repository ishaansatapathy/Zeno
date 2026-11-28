alter table playback_sessions add column telemetry_watch_ms bigint not null default 0
    check (telemetry_watch_ms >= 0);

-- Bucket by session start day so a retry across UTC midnight has the same uniqueness key.
-- Receive time is set by the server. Events outlive the shorter playback session retention.
create table playback_events (
    session_day date not null,
    session_id uuid not null,
    video_id uuid not null,
    seq integer not null check (seq between 0 and 8191),
    received_at timestamptz not null default statement_timestamp(),
    kind text not null check (kind in ('play_start', 'first_frame', 'rebuffer_start',
        'rebuffer_end', 'quality_change', 'error', 'seek', 'watch_time', 'ended')),
    value integer check (value is null or value >= 0),
    primary key (session_day, session_id, seq)
) partition by range (session_day);

create index playback_events_video_received on playback_events (video_id, received_at);

create function maintain_playback_event_partitions(today date) returns void
language plpgsql as $$
declare
    offset_days integer;
    day_key date;
    name text;
begin
    -- Several API instances run the same sweep.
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
        select child.relname from pg_inherits i join pg_class child on child.oid = i.inhrelid
        where i.inhparent = 'playback_events'::regclass
          and child.relname ~ '^playback_events_[0-9]{8}$'
          and child.relname < ('playback_events_' || to_char(today - 89, 'YYYYMMDD'))
    loop
        execute format('drop table %I', name);
    end loop;
end;
$$;

select maintain_playback_event_partitions((now() at time zone 'UTC')::date);
