use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

const PROVIDER: &str = "google";

/// One sign-in on its way through Google, as `take_flow` hands it back.
#[derive(Debug, sqlx::FromRow)]
pub struct FlowRow {
    pub code_verifier: String,
    pub nonce: String,
    pub next_path: String,
    pub link_user_id: Option<Uuid>,
    /// False once its ten minutes are up: it is deleted either way.
    pub live: bool,
}

pub struct NewFlow<'a> {
    pub state_hash: &'a [u8],
    pub code_verifier: &'a str,
    pub nonce: &'a str,
    pub next_path: &'a str,
    pub link_user_id: Option<Uuid>,
    pub expires_at: DateTime<Utc>,
}

pub async fn insert_flow<'e>(
    db: impl PgExecutor<'e>,
    flow: &NewFlow<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into oauth_sign_in_flows (state_hash, provider, code_verifier, nonce, next_path, link_user_id, expires_at) \
         values ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(flow.state_hash)
    .bind(PROVIDER)
    .bind(flow.code_verifier)
    .bind(flow.nonce)
    .bind(flow.next_path)
    .bind(flow.link_user_id)
    .bind(flow.expires_at)
    .execute(db)
    .await?;
    Ok(())
}

/// Spends the flow: exactly one request that brings its state back gets it.
pub async fn take_flow<'e>(
    db: impl PgExecutor<'e>,
    state_hash: &[u8],
) -> Result<Option<FlowRow>, sqlx::Error> {
    sqlx::query_as(
        "delete from oauth_sign_in_flows where state_hash = $1 and provider = $2 \
         returning code_verifier, nonce, next_path, link_user_id, expires_at > now() as live",
    )
    .bind(state_hash)
    .bind(PROVIDER)
    .fetch_optional(db)
    .await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct IdentityRow {
    pub user_id: Uuid,
    pub subject: String,
    pub email: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
}

pub async fn find_identity<'e>(
    db: impl PgExecutor<'e>,
    subject: &str,
) -> Result<Option<IdentityRow>, sqlx::Error> {
    sqlx::query_as(
        "select user_id, subject, email, created_at, last_used_at from oauth_identities \
         where provider = $1 and subject = $2",
    )
    .bind(PROVIDER)
    .bind(subject)
    .fetch_optional(db)
    .await
}

pub async fn identity_of_user<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Option<IdentityRow>, sqlx::Error> {
    sqlx::query_as(
        "select user_id, subject, email, created_at, last_used_at from oauth_identities \
         where provider = $1 and user_id = $2",
    )
    .bind(PROVIDER)
    .bind(user_id)
    .fetch_optional(db)
    .await
}

/// `false` when the Google account, or this account's Google slot, was taken first.
pub async fn insert_identity(
    db: &mut PgConnection,
    user_id: Uuid,
    subject: &str,
    email: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let inserted = sqlx::query(
        "insert into oauth_identities (user_id, provider, subject, email) values ($1, $2, $3, $4) \
         on conflict do nothing",
    )
    .bind(user_id)
    .bind(PROVIDER)
    .bind(subject)
    .bind(email)
    .execute(db)
    .await?;
    Ok(inserted.rows_affected() == 1)
}

/// Notes a sign-in, and the address Google has for the person now.
pub async fn touch_identity<'e>(
    db: impl PgExecutor<'e>,
    subject: &str,
    email: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update oauth_identities set last_used_at = now(), email = coalesce($3, email) \
         where provider = $1 and subject = $2",
    )
    .bind(PROVIDER)
    .bind(subject)
    .bind(email)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn delete_identity<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let deleted = sqlx::query("delete from oauth_identities where provider = $1 and user_id = $2")
        .bind(PROVIDER)
        .bind(user_id)
        .execute(db)
        .await?;
    Ok(deleted.rows_affected() > 0)
}

/// A Google identity waiting for its person to finish making an account.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PendingRow {
    pub subject: String,
    pub email: String,
    pub name: Option<String>,
    pub next_path: String,
}

pub struct NewPending<'a> {
    pub token_hash: &'a [u8],
    pub subject: &'a str,
    pub email: &'a str,
    pub name: Option<&'a str>,
    pub next_path: &'a str,
    pub expires_at: DateTime<Utc>,
}

pub async fn insert_pending<'e>(
    db: impl PgExecutor<'e>,
    pending: &NewPending<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into oauth_pending_signups (token_hash, provider, subject, email, name, next_path, expires_at) \
         values ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(pending.token_hash)
    .bind(PROVIDER)
    .bind(pending.subject)
    .bind(pending.email)
    .bind(pending.name)
    .bind(pending.next_path)
    .bind(pending.expires_at)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn peek_pending<'e>(
    db: impl PgExecutor<'e>,
    token_hash: &[u8],
) -> Result<Option<PendingRow>, sqlx::Error> {
    sqlx::query_as(
        "select subject, email, name, next_path from oauth_pending_signups \
         where token_hash = $1 and provider = $2 and expires_at > now()",
    )
    .bind(token_hash)
    .bind(PROVIDER)
    .fetch_optional(db)
    .await
}

/// Spends the pending sign-up: exactly one request that brings its token gets it.
pub async fn take_pending<'e>(
    db: impl PgExecutor<'e>,
    token_hash: &[u8],
) -> Result<Option<PendingRow>, sqlx::Error> {
    sqlx::query_as(
        "delete from oauth_pending_signups \
         where token_hash = $1 and provider = $2 and expires_at > now() \
         returning subject, email, name, next_path",
    )
    .bind(token_hash)
    .bind(PROVIDER)
    .fetch_optional(db)
    .await
}

/// Drops sign-ins that never came back and sign-ups that were never finished.
pub async fn purge_expired<'e, E>(db: E) -> Result<u64, sqlx::Error>
where
    E: PgExecutor<'e> + Copy,
{
    let flows = sqlx::query("delete from oauth_sign_in_flows where expires_at <= now()")
        .execute(db)
        .await?
        .rows_affected();
    let pending = sqlx::query("delete from oauth_pending_signups where expires_at <= now()")
        .execute(db)
        .await?
        .rows_affected();
    Ok(flows + pending)
}
