create table content_key_retirements (
    version integer primary key check (version between 1 and 255),
    retired_at timestamptz not null default now()
);

create table content_key_wrap_versions (
    version integer primary key check (version between 1 and 255)
);
insert into content_key_wrap_versions(version) select generate_series(1,255);

-- Nullable for pre-migration rows, so this change does not rewrite the key table.
-- The CLI's retirement check counts the actual envelope byte, including these old rows.
alter table video_keys add column wrapping_version integer;
alter table video_keys add constraint video_keys_wrapping_version_fkey
    foreign key(wrapping_version) references content_key_wrap_versions(version) not valid;

-- A foreign key protects the retirement fence even when a writer has an older snapshot.
create function assign_video_key_wrapping_version() returns trigger language plpgsql as $$
begin
    new.wrapping_version := get_byte(new.wrapped_key,0);
    return new;
end;
$$;

create trigger video_keys_retirement_guard
before insert or update of wrapped_key, wrapping_version on video_keys
for each row execute function assign_video_key_wrapping_version();
