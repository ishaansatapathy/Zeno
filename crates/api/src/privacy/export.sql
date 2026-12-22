-- Explicit projections keep authentication hashes, payment payloads, capability codes,
-- other people's details and internal objects out of the export.
select jsonb_build_object(
    'format', 1,
    'generated_at', now(),
    'account', jsonb_build_object('id', u.id, 'name', u.name, 'email', u.email,
        'phone', u.phone, 'role', u.role, 'created_at', u.created_at, 'email_verified_at', u.email_verified_at),
    'creator_profile', (select jsonb_build_object('handle', p.handle, 'display_name', p.display_name,
        'bio', p.bio, 'links', p.links, 'created_at', p.created_at, 'updated_at', p.updated_at)
        from creator_profiles p where p.user_id = u.id),
    'enrollments', coalesce((select jsonb_agg(jsonb_build_object('course_id', e.course_id,
        'source', e.source, 'created_at', e.created_at, 'expires_at', e.expires_at,
        'revoked_at', e.revoked_at) order by e.created_at, e.id) from enrollments e where e.user_id = u.id), '[]'),
    'orders', coalesce((select jsonb_agg(jsonb_build_object('id', o.id, 'course_id', o.course_id,
        'amount_paise', o.amount_paise, 'currency', o.currency, 'status', o.status, 'created_at', o.created_at)
        order by o.created_at, o.id) from orders o where o.user_id = u.id), '[]'),
    'lesson_progress', coalesce((select jsonb_agg(jsonb_build_object('lesson_id', p.lesson_id,
        'last_position_seconds', p.last_position_seconds, 'furthest_seconds', p.furthest_seconds,
        'watched_seconds', p.watched_seconds, 'completed_at', p.completed_at, 'last_watched_at', p.last_watched_at)
        order by p.lesson_id) from lesson_progress p where p.user_id = u.id), '[]'),
    'sessions', coalesce((select jsonb_agg(jsonb_build_object('user_agent', s.user_agent,
        'ip', s.ip, 'created_at', s.created_at, 'expires_at', s.expires_at, 'revoked_at', s.revoked_at)
        order by s.created_at, s.id) from sessions s where s.user_id = u.id), '[]'),
    'sign_in_connections', coalesce((select jsonb_agg(jsonb_build_object('provider', i.provider,
        'email', i.email, 'connected_at', i.created_at, 'last_used_at', i.last_used_at)
        order by i.created_at, i.provider) from oauth_identities i where i.user_id = u.id), '[]'),
    'consents', coalesce((select jsonb_agg(jsonb_build_object('privacy_version', c.privacy_version,
        'terms_version', c.terms_version, 'analytics', c.analytics, 'marketing_email', c.marketing_email,
        'recorded_at', c.recorded_at) order by c.id) from consents c where c.user_id = u.id), '[]'),
    'playback_summary', (select jsonb_build_object('sessions', count(*),
        'watch_milliseconds', coalesce(sum(s.telemetry_watch_ms), 0), 'last_started_at', max(s.started_at))
        from playback_sessions s where s.user_id = u.id),
    'auth_events_summary', (select jsonb_build_object('count', count(*), 'last_at', max(e.created_at))
        from auth_events e where e.user_id = u.id)
)::text
from users u where u.id = $1
