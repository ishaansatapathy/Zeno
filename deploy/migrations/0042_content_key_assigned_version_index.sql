-- no-transaction
create index concurrently video_keys_assigned_wrap_version on video_keys(wrapping_version) where wrapping_version is not null;
