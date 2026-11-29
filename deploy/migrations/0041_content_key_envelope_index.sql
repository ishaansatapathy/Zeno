-- no-transaction
create index concurrently video_keys_wrap_version on video_keys(get_byte(wrapped_key,0),video_id);
