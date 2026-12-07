#!/bin/sh
# Runs once, when the database is first created (the stock entrypoint runs everything in
# /docker-entrypoint-initdb.d). Four roles instead of one superuser:
#
#   zeno_migrator  owns the database and the schema. Applies migrations (`api --migrate`), nothing else uses it.
#   zeno_app       what the api, key server and worker log in as: read and write rows, change no schema.
#   zeno_backup    what the backup job logs in as: reads everything (pg_read_all_data), writes nothing.
#   zeno_readonly  exists for analytics. It can connect and see nothing until a person grants it
#                  specific tables on purpose: the schema holds password hashes and wrapped keys.
#
# Tables the migrator creates later are readable and writable by zeno_app automatically (default privileges).
set -eu
secret() { cat "/run/secrets/$1"; }

psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" \
     -v migrator_pw="$(secret pg_migrator_password)" \
     -v app_pw="$(secret pg_app_password)" \
     -v readonly_pw="$(secret pg_readonly_password)"      -v backup_pw="$(secret pg_backup_password)" <<'SQL'
select current_database() as db \gset

create role zeno_migrator login password :'migrator_pw';
create role zeno_app      login password :'app_pw';
create role zeno_readonly login password :'readonly_pw';
create role zeno_backup   login password :'backup_pw';
grant pg_read_all_data to zeno_backup;

alter database :"db" owner to zeno_migrator;
revoke all on database :"db" from public;
grant connect on database :"db" to zeno_migrator, zeno_app, zeno_readonly, zeno_backup;

alter schema public owner to zeno_migrator;
revoke all on schema public from public;
grant usage on schema public to zeno_app, zeno_readonly, zeno_backup;

alter default privileges for role zeno_migrator in schema public
    grant select, insert, update, delete on tables to zeno_app;
alter default privileges for role zeno_migrator in schema public
    grant usage, select on sequences to zeno_app;
SQL
