alter table enrollment_events drop constraint enrollment_events_action_check;
alter table enrollment_events add constraint enrollment_events_action_check
    check (action in ('created', 'reactivated', 'revoked', 'extended', 'sessions_stopped'));

-- The login family survives cookie rotation. Older playback rows fall back to their stream ID.
alter table playback_sessions add column viewer_family_id uuid;
create index playback_sessions_student_lessons on playback_sessions(user_id,lesson_id,last_seen_at desc)
    where lesson_id is not null;
create index playback_sessions_active_lessons on playback_sessions(lesson_id,last_seen_at desc,user_id)
    where lesson_id is not null and ended_at is null;

create index users_roster_name_search on users using gin (name gin_trgm_ops);
create index users_roster_email_search on users using gin (email gin_trgm_ops);
create index users_roster_phone_search on users using gin (phone gin_trgm_ops);

create function course_active_student_streams(course uuid, idle_seconds double precision)
returns table(viewer_id uuid, device_id uuid) language sql stable as $$
    select s.user_id, coalesce(s.viewer_family_id, s.id)
    from lessons l join playback_sessions s on s.lesson_id=l.id and s.video_id=l.video_id
    join videos v on v.id=s.video_id
    join enrollments e on e.course_id=l.course_id and e.user_id=s.user_id
    where l.course_id=course and l.deleted_at is null and v.deleted_at is null and v.status='ready'
      and e.revoked_at is null and (e.expires_at is null or e.expires_at>now())
      and s.ended_at is null and s.expires_at>now()
      and s.last_seen_at>=now()-make_interval(secs => idle_seconds)
$$;
