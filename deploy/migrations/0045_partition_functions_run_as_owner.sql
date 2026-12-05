-- The API calls these two functions as it starts and as it runs, and they create and drop partitions.
-- Run as the application's own database role, which production limits to reading and writing rows,
-- both would fail ("must be owner of table"). Making them run as their owner (the role that applied the
-- schema) lets the application keep its partitions rolling without being allowed to change the schema.
--
-- `search_path` is pinned because a function that runs with its owner's rights must not resolve a name
-- through a schema the caller can write to.
alter function maintain_playback_event_partitions(date)
    security definer set search_path = public, pg_temp;
alter function maintain_lesson_sample_partitions(date)
    security definer set search_path = public, pg_temp;
