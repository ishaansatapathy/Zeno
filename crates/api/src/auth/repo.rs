use chrono::{DateTime, Utc};
use sqlx::types::ipnetwork::IpNetwork;
use sqlx::PgExecutor;
use uuid::Uuid;
use zeno_core::model::Role;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct UserRow {
    pub id: Uuid,
    pub name: String,
    pub email: Option<String>,
    pub password_hash: String,
    pub role: Role,
    pub email_verified_at: Option<DateTime<Utc>>,
}

/// Read the current role and deny revoked sessions even when Redis is unavailable.
pub async fn session_role(
    db: impl PgExecutor<'_>,
    user: Uuid,
    session: Uuid,
    family: Option<Uuid>,
) -> Result<Option<Role>, sqlx::Error> {
    sqlx::query_scalar(
        "select u.role from users u join sessions s on s.user_id=u.id
         where u.id=$1 and s.id=$2 and ($3::uuid is null or s.family_id=$3)
           and u.suspended_at is null and s.revoked_at is null
           and s.expires_at>now() and s.absolute_expires_at>now()",
    )
    .bind(user)
    .bind(session)
    .bind(family)
    .fetch_optional(db)
    .await
}

/// Serialize issuance and rotation with moderation and force sign-out.
pub async fn lock_active_user(
    db: &mut sqlx::PgConnection,
    user: Uuid,
) -> Result<bool, sqlx::Error> {
    let row: Option<Uuid> = sqlx::query_scalar(
        "select id from users where id=$1 and suspended_at is null for no key update",
    )
    .bind(user)
    .fetch_optional(db)
    .await?;
    Ok(row.is_some())
}

/// Hold an in-flight write against erasure until its transaction settles.
pub async fn lock_unerased_user(
    db: &mut sqlx::PgConnection,
    user: Uuid,
) -> Result<bool, sqlx::Error> {
    let row: Option<Uuid> =
        sqlx::query_scalar("select id from users where id=$1 and erased_at is null for key share")
            .bind(user)
            .fetch_optional(db)
            .await?;
    Ok(row.is_some())
}

pub async fn update_name<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
    name: &str,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as(
        "update users set name = $2, updated_at = now() where id = $1          returning id, name, email, password_hash, role, email_verified_at",
    )
    .bind(id)
    .bind(name)
    .fetch_optional(db)
    .await
}

pub async fn find_user_by_email<'e>(
    db: impl PgExecutor<'e>,
    email: &str,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as(
        "select id, name, email, password_hash, role, email_verified_at from users where email = $1",
    )
    .bind(email)
    .fetch_optional(db)
    .await
}

pub async fn find_user_by_id<'e>(
    db: impl PgExecutor<'e>,
    id: Uuid,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as(
        "select id, name, email, password_hash, role, email_verified_at from users where id = $1",
    )
    .bind(id)
    .fetch_optional(db)
    .await
}

/// Returns `None` when the email is already taken. Letting the database arbitrate (rather
/// than checking first) keeps concurrent sign-ups for one address race-free.
pub async fn insert_user<'e>(
    db: impl PgExecutor<'e>,
    name: &str,
    email: &str,
    password_hash: &str,
    role: Role,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as(
        "insert into users (name, email, password_hash, role) values ($1, $2, $3, $4) \
         on conflict (email) do nothing \
         returning id, name, email, password_hash, role, email_verified_at",
    )
    .bind(name)
    .bind(email)
    .bind(password_hash)
    .bind(role)
    .fetch_optional(db)
    .await
}

/// An account made through Google: its address is verified (Google did that) and it has no password, which `''`
/// stands for because no password can match it. `None` when the address is already taken.
pub async fn insert_user_without_password<'e>(
    db: impl PgExecutor<'e>,
    name: &str,
    email: &str,
    role: Role,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query_as(
        "insert into users (name, email, password_hash, role, email_verified_at) values ($1, $2, '', $3, now()) \
         on conflict (email) do nothing \
         returning id, name, email, password_hash, role, email_verified_at",
    )
    .bind(name)
    .bind(email)
    .bind(role)
    .fetch_optional(db)
    .await
}

/// Someone proved they hold the mailbox of an account nobody ever verified. Whoever registered it did not, so the
/// password they chose is dropped along with the doubt. `false` if the account was verified (or erased) meanwhile.
pub async fn claim_unverified<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let claimed = sqlx::query(
        "update users set email_verified_at = now(), password_hash = '', updated_at = now() \
         where id = $1 and email_verified_at is null and erased_at is null",
    )
    .bind(user_id)
    .execute(db)
    .await?;
    Ok(claimed.rows_affected() == 1)
}

pub async fn mark_email_verified<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update users set email_verified_at = coalesce(email_verified_at, now()), updated_at = now() where id = $1",
    )
    .bind(user_id)
    .execute(db)
    .await?;
    Ok(())
}

/// Resetting through an emailed link proves control of the mailbox, so it also verifies it.
pub async fn update_password<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    password_hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update users set password_hash = $2, email_verified_at = coalesce(email_verified_at, now()), updated_at = now() where id = $1",
    )
    .bind(user_id)
    .bind(password_hash)
    .execute(db)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "auth_token_purpose", rename_all = "snake_case")]
pub enum TokenPurpose {
    EmailVerification,
    PasswordReset,
}

pub async fn invalidate_auth_tokens<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    purpose: TokenPurpose,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update auth_tokens set used_at = now() where user_id = $1 and purpose = $2 and used_at is null",
    )
    .bind(user_id)
    .bind(purpose)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn insert_auth_token<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    purpose: TokenPurpose,
    token_hash: &[u8],
    expires_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into auth_tokens (user_id, purpose, token_hash, expires_at) values ($1, $2, $3, $4)",
    )
    .bind(user_id)
    .bind(purpose)
    .bind(token_hash)
    .bind(expires_at)
    .execute(db)
    .await?;
    Ok(())
}

/// Read-only check, so obviously bad tokens can be turned away before doing expensive work.
pub async fn auth_token_is_usable<'e>(
    db: impl PgExecutor<'e>,
    token_hash: &[u8],
    purpose: TokenPurpose,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "select exists(select 1 from auth_tokens where token_hash = $1 and purpose = $2 and used_at is null and expires_at > now())",
    )
    .bind(token_hash)
    .bind(purpose)
    .fetch_one(db)
    .await
}

/// Atomically spends a token. Exactly one concurrent caller can get `Some`.
pub async fn consume_auth_token<'e>(
    db: impl PgExecutor<'e>,
    token_hash: &[u8],
    purpose: TokenPurpose,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "update auth_tokens set used_at = now() \
         where token_hash = $1 and purpose = $2 and used_at is null and expires_at > now() \
         returning user_id",
    )
    .bind(token_hash)
    .bind(purpose)
    .fetch_optional(db)
    .await
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SessionRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub family_id: Uuid,
    pub expires_at: DateTime<Utc>,
    pub absolute_expires_at: DateTime<Utc>,
    pub rotated_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

pub struct NewSession<'a> {
    pub user_id: Uuid,
    pub family_id: Uuid,
    pub token_hash: &'a [u8],
    pub user_agent: Option<&'a str>,
    pub ip: Option<IpNetwork>,
    pub expires_at: DateTime<Utc>,
    pub absolute_expires_at: DateTime<Utc>,
}

pub async fn insert_session<'e>(
    db: impl PgExecutor<'e>,
    session: &NewSession<'_>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "insert into sessions (user_id, family_id, refresh_token_hash, user_agent, ip, expires_at, absolute_expires_at) \
         values ($1, $2, $3, $4, $5, $6, $7) returning id",
    )
    .bind(session.user_id)
    .bind(session.family_id)
    .bind(session.token_hash)
    .bind(session.user_agent)
    .bind(session.ip)
    .bind(session.expires_at)
    .bind(session.absolute_expires_at)
    .fetch_one(db)
    .await
}

pub async fn find_session_by_token_hash<'e>(
    db: impl PgExecutor<'e>,
    token_hash: &[u8],
) -> Result<Option<SessionRow>, sqlx::Error> {
    sqlx::query_as(
        "select id, user_id, family_id, expires_at, absolute_expires_at, rotated_at, revoked_at \
         from sessions where refresh_token_hash = $1",
    )
    .bind(token_hash)
    .fetch_optional(db)
    .await
}

/// Returns `false` if someone else rotated (or revoked) the session first.
pub async fn mark_session_rotated<'e>(
    db: impl PgExecutor<'e>,
    session_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "update sessions set rotated_at = now() where id = $1 and rotated_at is null and revoked_at is null",
    )
    .bind(session_id)
    .execute(db)
    .await?;
    Ok(result.rows_affected() == 1)
}

pub async fn revoke_family<'e>(
    db: impl PgExecutor<'e>,
    family_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "update sessions set revoked_at = now() where family_id = $1 and revoked_at is null",
    )
    .bind(family_id)
    .execute(db)
    .await?;
    Ok(())
}

/// Returns the families that were just revoked so their access tokens can be cut off too.
pub async fn revoke_user_sessions<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut families: Vec<Uuid> = sqlx::query_scalar(
        "update sessions set revoked_at = now() where user_id = $1 and revoked_at is null returning family_id",
    )
    .bind(user_id)
    .fetch_all(db)
    .await?;
    families.sort_unstable();
    families.dedup();
    Ok(families)
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub sessions: u64,
    pub tokens: u64,
    pub events: u64,
    pub emails: u64,
    /// Google sign-ins that never came back, and Google sign-ups never finished.
    pub sign_in_flows: u64,
}

/// Deletes rows that can no longer matter. A rotated token must stay until its own expiry so
/// reuse can still be detected; revoked and past-lifetime rows are dead either way (a
/// replay of a deleted token is refused exactly like a revoked one). Audit events are kept
/// for a year, then dropped to honour data minimisation; delivered or abandoned outbox rows
/// (already blanked) go after a week.
pub async fn purge_expired<'e, E>(db: E) -> Result<Purged, sqlx::Error>
where
    E: PgExecutor<'e> + Copy,
{
    use crate::privacy::retention::{
        AUTH_EVENT_DAYS, EXPIRED_SESSION_DAYS, ONE_TIME_TOKEN_DAYS, OUTBOX_DAYS,
        REVOKED_SESSION_DAYS,
    };
    let sessions = sqlx::query(
        "delete from sessions where absolute_expires_at < now() \
            or expires_at < now() - make_interval(days => $1) \
            or revoked_at < now() - make_interval(days => $2)",
    )
    .bind(EXPIRED_SESSION_DAYS)
    .bind(REVOKED_SESSION_DAYS)
    .execute(db)
    .await?
    .rows_affected();
    let tokens = sqlx::query(
        "delete from auth_tokens where expires_at < now() - make_interval(days => $1) \
            or used_at < now() - make_interval(days => $1)",
    )
    .bind(ONE_TIME_TOKEN_DAYS)
    .execute(db)
    .await?
    .rows_affected();
    let events =
        sqlx::query("delete from auth_events where created_at < now() - make_interval(days => $1)")
            .bind(AUTH_EVENT_DAYS)
            .execute(db)
            .await?
            .rows_affected();
    let emails = sqlx::query(
        "delete from email_outbox where coalesce(sent_at, failed_at) < now() - make_interval(days => $1)",
    )
    .bind(OUTBOX_DAYS)
    .execute(db)
    .await?
    .rows_affected();
    let sign_in_flows = crate::auth::google::repo::purge_expired(db).await?;
    Ok(Purged {
        sessions,
        tokens,
        events,
        emails,
        sign_in_flows,
    })
}
