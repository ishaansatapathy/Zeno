# Sign in with Google

"Continue with Google" on the sign-in and sign-up pages, and "Connect Google" in Settings. It is off until a Google
OAuth client is configured: with no client ID and secret, the API says so (`GET /v1/auth/providers` answers
`{"google": false}`) and the web app shows no Google button.

## Make the OAuth client (once per environment)

In [Google Cloud console](https://console.cloud.google.com/):

1. Pick or create a project for Zeno.
2. **Google Auth Platform → Branding**: app name, a support email, and the home page and privacy policy addresses.
   **Audience**: External. While the app is in *Testing*, only the test users listed there can sign in; publish it to
   let anyone in. Zeno asks only for `openid email profile`, which need no review by Google.
3. **Clients → Create client → Web application**. Under *Authorised redirect URIs* add, exactly (scheme, host and
   port must match `CLIENT_URL`, with no trailing slash):
   - local: `http://localhost:3000/v1/auth/google/callback`
   - production: `https://<APP_ADDR>/v1/auth/google/callback`

   *Authorised JavaScript origins* can stay empty: the browser never talks to Google's APIs itself.
4. Copy the **client ID** (ends in `.apps.googleusercontent.com`) and the **client secret** (starts `GOCSPX-`).

## Switch it on

Local: put both in `.env` and restart the API.

```sh
GOOGLE_CLIENT_ID=1234567890-abc123.apps.googleusercontent.com
GOOGLE_CLIENT_SECRET=GOCSPX-...
```

Production: the client ID goes in `deploy/prod.env` as `GOOGLE_CLIENT_ID`; the secret is a file, like every other
secret (`deploy/scripts/init-secrets.sh` makes it empty):

```sh
printf '%s' 'GOCSPX-...' > deploy/secrets/google_client_secret
docker compose --env-file deploy/prod.env -f deploy/compose.prod.yml up -d api
```

The API refuses to start with one of the two and not the other, with a client ID that is not Google's shape, or, in
production, with `GOOGLE_AUTH_URL` or `GOOGLE_TOKEN_URL` set (those point at a stand-in for Google and exist for
development only: the sign-in trusts the ID token because it comes from Google's own address over TLS).

## How it works

`GET /v1/auth/google/start?next=/path` stores the attempt (a hash of its `state`, the PKCE verifier and the nonce) for
ten minutes, puts the state in an HttpOnly cookie (`zeno_gs`, path `/v1/auth/google`) and sends the browser to Google.
Google sends it back to `/v1/auth/google/callback`, where the state must match the cookie and the stored attempt (each
used once), the code is traded for an ID token with Google directly, and the token's issuer, audience, expiry and nonce
are checked.

Who signed in is decided by Google's id for the person (`sub`), never by the address alone:

| Google says | Zeno does |
| --- | --- |
| a `sub` an account already has | signs in to that account, whatever the address is now |
| an unverified address, and no account knows the `sub` | refuses: `google_unverified` |
| a verified address an account has, and Google runs the mailbox (Gmail, or the account's own Workspace domain via `hd`) | connects Google to that account and signs in; the account's address gets a notice. If nobody ever verified that account, its password is dropped and the address is verified now |
| a verified address an account has, and Google does not run the mailbox | refuses: `google_link_required` (sign in with the password, then connect Google in Settings) |
| a verified address no account has | `/register/google`: the person confirms they are 18 or over and chooses student or creator, then the account is made with no password |

Connecting from Settings (`POST /v1/auth/google/connect`) asks for the current password again, so that a session
someone else holds cannot add a way in that outlives it. Disconnecting (`DELETE /v1/auth/google`) is refused for an
account with no password, because Google is its only way in; its person sets a password through "Forgot password".

When a sign-in does not work, the browser lands on `/login?error=<code>` (or `/settings?google=<code>`), and the page
says why: `google_cancelled`, `google_expired`, `google_failed`, `google_unverified`, `google_link_required`,
`account_restricted`, `google_in_use`, `google_already_connected`, `google_unavailable`, `too_many_attempts`.

Erasing an account removes its Google sign-in (a trigger on the tombstone); the data export lists it under
`sign_in_connections`. The hourly sweep removes attempts and sign-ups that were never finished.

## When it goes wrong

- **Google shows `Error 400: redirect_uri_mismatch`.** The redirect URI in Google Cloud is not exactly
  `CLIENT_URL` + `/v1/auth/google/callback`. Check the scheme and the port.
- **`/login?error=google_failed`.** The API log says which part failed: `Google did not trade the sign-in code`
  (`invalid_client` is a wrong secret; `invalid_grant` is a code used twice or a clock far off) or
  `refused Google's ID token` (with the reason).
- **`/login?error=google_expired`.** The person took more than ten minutes on Google's page, or finished in another
  browser or a private window than the one that started.
- **Only some people can sign in.** The app is still in *Testing* in Google Cloud (Audience).

## Rotating the secret

Google Cloud lets a client have two secrets at once: add a new one, write it to the secret file (or `.env`), restart
the API, then disable and delete the old one in Google Cloud.
