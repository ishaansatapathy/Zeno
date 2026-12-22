#!/usr/bin/env bash
# Generates the secrets a new deployment needs, as files under deploy/secrets/ (which git ignores):
# random passwords and keys, and a private certificate authority with a certificate for Postgres.
#
#   deploy/scripts/init-secrets.sh                  # create what is missing; never overwrites
#   deploy/scripts/init-secrets.sh --dev-storage    # also write the local MinIO and test-payment values, for a local trial only
#
# What it cannot make: the object-storage keys, the payment provider's keys and webhook secret. Put those in
# deploy/secrets/ yourself (names in docs/runbooks/containers.md). Compose refuses to start if one is missing.
#
# Losing content_key_secret makes every stored video key unreadable. Back it up somewhere other than this host.
set -euo pipefail

dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/secrets"
mkdir -p "$dir"
chmod 700 "$dir"
cd "$dir"

put() { # put <name> <value>: write only if absent
  if [ -e "$1" ]; then echo "keep   $1"; else printf '%s' "$2" >"$1"; chmod 600 "$1"; echo "create $1"; fi
}
rand_hex() { openssl rand -hex "$1"; }

# Passwords are hex so they can sit inside a connection URL without escaping.
put pg_admin_password    "$(rand_hex 24)"
put pg_migrator_password "$(rand_hex 24)"
put pg_app_password      "$(rand_hex 24)"
put pg_readonly_password "$(rand_hex 24)"
put pg_backup_password   "$(rand_hex 24)"
put redis_password       "$(rand_hex 24)"

put database_url_migrator "postgres://zeno_migrator:$(cat pg_migrator_password)@postgres:5432/zeno?sslmode=verify-full&sslrootcert=/run/secrets/pg_ca_cert"
put database_url_app      "postgres://zeno_app:$(cat pg_app_password)@postgres:5432/zeno?sslmode=verify-full&sslrootcert=/run/secrets/pg_ca_cert"
put database_url_backup   "postgres://zeno_backup:$(cat pg_backup_password)@postgres:5432/zeno?sslmode=verify-full&sslrootcert=/run/secrets/pg_ca_cert"
put redis_url             "redis://:$(cat redis_password)@redis:6379"

# Signs login tokens: at least 32 bytes.
put jwt_access_secret     "$(openssl rand -base64 48 | tr -d '\n')"
# Signs playback tokens; the api and the key server must share it.
put playback_token_secret "$(openssl rand -base64 48 | tr -d '\n')"
# Wraps every video's content key (32 bytes, base64).
put content_key_secret    "$(openssl rand -base64 32 | tr -d '\n')"

# Google sign-in's client secret. Empty means no Google button; paste the secret from Google Cloud over it to switch it
# on (and set GOOGLE_CLIENT_ID in deploy/prod.env). See docs/runbooks/google-sign-in.md.
put google_client_secret  ""

# A private certificate authority, and a certificate for the database signed by it. The services verify the
# database against ca.crt (sslmode=verify-full), so a connection cannot be redirected to an impostor.
if [ ! -e pg_ca_cert ]; then
  openssl req -x509 -newkey rsa:3072 -nodes -days 3650 -subj "/CN=Zeno internal CA" \
    -keyout pg_ca_key -out pg_ca_cert 2>/dev/null
  chmod 600 pg_ca_key; echo "create pg_ca_cert, pg_ca_key (keep pg_ca_key off the server once certificates are issued)"
fi
if [ ! -e pg_server_cert ]; then
  openssl req -newkey rsa:3072 -nodes -subj "/CN=postgres" -keyout pg_server_key -out pg_server.csr 2>/dev/null
  printf 'subjectAltName=DNS:postgres\nextendedKeyUsage=serverAuth\n' >pg_server.ext
  openssl x509 -req -in pg_server.csr -CA pg_ca_cert -CAkey pg_ca_key -CAcreateserial -days 365 \
    -extfile pg_server.ext -out pg_server_cert 2>/dev/null
  rm -f pg_server.csr pg_server.ext pg_ca_cert.srl
  chmod 600 pg_server_key; echo "create pg_server_cert, pg_server_key (valid 365 days: renew before it ends)"
fi
# Containers run as other users than the one who ran this script, and read secrets through a bind mount.
chmod 644 pg_ca_cert pg_server_cert

if [ "${1:-}" = "--dev-storage" ]; then
  put s3_access_key         "zeno-dev"
  put s3_secret_key         "zeno-dev-secret"
  put razorpay_key_id       "not-used-with-the-fake-provider"
  put razorpay_key_secret   "not-used-with-the-fake-provider"
  put razorpay_webhook_secret "not-used-with-the-fake-provider"
fi

# Services read these as unprivileged users through a bind mount, so the files are world-readable on the host;
# what protects them is the directory (mode 700, so only its owner and root can reach them).
find . -maxdepth 1 -type f ! -name 'pg_ca_key' -exec chmod 644 {} +
echo "done: $dir"
