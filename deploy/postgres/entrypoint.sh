#!/bin/sh
# Postgres refuses a TLS private key that other users can read, and a file mounted from the host keeps the
# host's owner and mode. So the key is copied to a place the postgres user owns, with mode 0600, and the
# stock entrypoint is started from there. Nothing else about the image is changed.
set -eu
dir=/var/lib/postgresql/tls
mkdir -p "$dir"
install -m 0644 -o postgres -g postgres /run/secrets/pg_server_cert "$dir/server.crt"
install -m 0600 -o postgres -g postgres /run/secrets/pg_server_key "$dir/server.key"
exec docker-entrypoint.sh "$@"
