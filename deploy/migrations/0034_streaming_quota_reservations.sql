-- High water mark for signed parts of an open recording.
alter table videos add column upload_reserved_bytes bigint not null default 0
    check (upload_reserved_bytes >= 0);
