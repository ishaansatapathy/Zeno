-- Test data for the load tests: a catalogue and a user base of a realistic shape, in a throw-away database.
--
--   psql ... -v hash="$(…argon2 hash of the shared password…)" -f deploy/loadtest/seed.sql
--
-- 200 creators, 20 000 published courses with titles drawn from a word list (so searches match many or few), and
-- 20 000 students who share one password (the hash is passed in, so logins cost what a real login costs).
-- No enrolments or videos: the scenarios here do not need them (see deploy/loadtest/README.md for what is not covered). Run it on a database that has been migrated and holds
-- nothing else: it does not check.
\set ON_ERROR_STOP on

insert into users (id, name, email, password_hash, role, email_verified_at)
select gen_random_uuid(), 'Creator ' || g, 'creator' || g || '@load.test', :'hash', 'creator', now()
from generate_series(1, 200) g;

with words as (
  select array['python','rust','cooking','guitar','photography','finance','yoga','design','marketing','chess',
               'baking','statistics','piano','writing','drawing','excel','spanish','history','physics','robotics',
               'gardening','fitness','editing','sql','javascript','negotiation','painting','biology','economics','swift'] as w
), creators as (
  select id, row_number() over () as n from users where role = 'creator' and email like '%@load.test'
)
insert into courses (creator_id, title, short_description, description, price_paise, status, slug, published_at, language, level)
select c.id,
       initcap(w[1 + (g * 7) % 30]) || ' ' || w[1 + (g * 13) % 30] || ' for ' || (array['beginners','professionals','teams','kids','everyone'])[1 + g % 5] || ' ' || g,
       'Learn ' || w[1 + (g * 7) % 30] || ' and ' || w[1 + (g * 11) % 30] || ' step by step.',
       repeat('A longer description of this course, what is in it and who it is for. ', 5),
       case when g % 9 = 0 then 0 else 49900 + (g % 20) * 10000 end,
       'published', 'load-course-' || g,
       now() - (g || ' minutes')::interval,
       (array['en','hi','es'])[1 + g % 3], (array['beginner','intermediate','advanced','all_levels'])[1 + g % 4]
from generate_series(1, 20000) g, words, creators c
where c.n = 1 + g % 200;

insert into users (id, name, email, password_hash, role, email_verified_at)
select gen_random_uuid(), 'Student ' || g, 'student' || g || '@load.test', :'hash', 'student', now()
from generate_series(1, 20000) g;

analyze;
select (select count(*) from users) as users, (select count(*) from courses where status = 'published') as courses;
