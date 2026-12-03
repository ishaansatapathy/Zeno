use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{Acquire, FromRow, PgConnection};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::auth::tokens::{generate_opaque_token, hash_opaque_token};
use crate::error::ApiError;
use crate::mail::OutgoingEmail;
use crate::secret::Secret;
use crate::state::AppState;

use super::routes::conflict;

const TOKEN_HOURS: i64 = 1;
const POLL: Duration = Duration::from_secs(5);
const STORAGE_DEADLINE: Duration = Duration::from_secs(30);
const SUBJECT: &str = "Confirm your Zeno account deletion";

#[derive(Serialize, ToSchema, FromRow)]
pub struct DeletionStatus {
    pub pending_confirmation: bool,
    pub due_at: Option<DateTime<Utc>>,
    pub blocker: Option<String>,
}

#[derive(FromRow)]
struct Identity {
    email: String,
    password_hash: String,
}

#[derive(FromRow)]
struct Object {
    id: i64,
    user_id: Uuid,
    object_key: String,
    action: String,
    upload_id: String,
}

async fn lock_identity(db: &mut PgConnection, user: Uuid) -> Result<Identity, ApiError> {
    sqlx::query_as(
        "select email,password_hash from users where id=$1 and email is not null
         and email_verified_at is not null and suspended_at is null and erased_at is null for update",
    )
    .bind(user)
    .fetch_optional(db)
    .await?
    .ok_or_else(|| ApiError::unauthorized("unauthenticated", "Sign in to continue."))
}

async fn blocker(db: &mut PgConnection, user: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("select account_erasure_blocker($1)")
        .bind(user)
        .fetch_one(db)
        .await
}

fn blocked(code: &str) -> ApiError {
    let (code, message) = match code {
        "staff_account" => (
            "staff_account",
            "Staff accounts require an operator review.",
        ),
        "workspace_ownership" => (
            "workspace_ownership",
            "Transfer workspace ownership or close the workspace first.",
        ),
        "active_students" => (
            "active_students",
            "Resolve the active enrollments in your courses first.",
        ),
        "scheduled_classes" => (
            "scheduled_classes",
            "End or cancel your scheduled live classes first.",
        ),
        "shared_course_media" => (
            "shared_course_media",
            "Remove your videos from other active courses first.",
        ),
        "open_orders" => (
            "open_orders",
            "Wait for open orders to settle before deleting your account.",
        ),
        "open_refunds" => ("open_refunds", "Resolve pending refunds first."),
        "unsettled_balance" => (
            "unsettled_balance",
            "Settle your creator balance and pending payouts first.",
        ),
        "media_processing" => (
            "media_processing",
            "Finish or cancel active uploads and wait for media processing.",
        ),
        _ => (
            "erasure_on_hold",
            "Account deletion requires a privacy review.",
        ),
    };
    conflict(code, message)
}

pub async fn status(db: &sqlx::PgPool, user: Uuid) -> Result<DeletionStatus, sqlx::Error> {
    let found = sqlx::query_as(
        "select coalesce(token_expires_at>now(),false) pending_confirmation,due_at,blocker
         from account_erasures where user_id=$1",
    )
    .bind(user)
    .fetch_optional(db)
    .await?;
    Ok(found.unwrap_or(DeletionStatus {
        pending_confirmation: false,
        due_at: None,
        blocker: None,
    }))
}

pub async fn request(state: &AppState, user: Uuid, password: Secret) -> Result<(), ApiError> {
    let hash: Option<String> =
        sqlx::query_scalar("select password_hash from users where id=$1 and erased_at is null")
            .bind(user)
            .fetch_optional(&state.db)
            .await?;
    if password.expose().is_empty()
        || password.expose().len() > 1024
        || !state
            .passwords
            .verify(password.into_inner(), hash.clone())
            .await?
    {
        return Err(ApiError::forbidden(
            "wrong_password",
            "Enter your current password.",
        ));
    }
    let mut tx = state.db.begin().await?;
    let identity = lock_identity(&mut tx, user).await?;
    if Some(identity.password_hash) != hash {
        return Err(ApiError::forbidden(
            "wrong_password",
            "Enter your current password.",
        ));
    }
    if let Some(reason) = blocker(&mut tx, user).await? {
        return Err(blocked(&reason));
    }
    let raw = generate_opaque_token();
    let changed = sqlx::query(
        "insert into account_erasures(user_id,token_hash,token_expires_at)
         values($1,$2,now()+make_interval(hours=>$3))
         on conflict(user_id) do update set token_hash=excluded.token_hash,
             token_expires_at=excluded.token_expires_at,blocker=null
         where account_erasures.due_at is null",
    )
    .bind(user)
    .bind(hash_opaque_token(&raw))
    .bind(TOKEN_HOURS as i32)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0 {
        return Err(conflict(
            "deletion_scheduled",
            "Account deletion is already scheduled.",
        ));
    }
    discard_confirmation_mail(&mut tx, &identity.email).await?;
    crate::outbox::enqueue_in(
        &mut tx,
        OutgoingEmail {
            to: identity.email,
            subject: SUBJECT.into(),
            text: format!(
                "Sign in to Zeno, then open this one-hour link to confirm. After confirmation you have fourteen days to cancel.\n\n{}/settings#confirm-deletion={raw}",
                state.config.client_origin,
            ),
        },
        chrono::Duration::hours(TOKEN_HOURS),
    )
    .await?;
    tx.commit().await?;
    crate::outbox::kick(state);
    Ok(())
}

async fn discard_confirmation_mail(
    db: &mut PgConnection,
    recipient: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("delete from email_outbox where to_address=$1 and subject=$2")
        .bind(recipient)
        .bind(SUBJECT)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn confirm(
    state: &AppState,
    user: Uuid,
    token: Secret,
) -> Result<DeletionStatus, ApiError> {
    fn invalid() -> ApiError {
        ApiError::bad_request(
            "invalid_deletion_token",
            "This confirmation link is invalid or expired.",
        )
    }
    if token.expose().len() != 43 {
        return Err(invalid());
    }
    let mut tx = state.db.begin().await?;
    let identity = lock_identity(&mut tx, user).await?;
    if let Some(reason) = blocker(&mut tx, user).await? {
        return Err(blocked(&reason));
    }
    let row = sqlx::query_as(
        "update account_erasures set due_at=now()+make_interval(days=>$3), retry_at=now(),
            token_hash=null,token_expires_at=null,blocker=null
         where user_id=$1 and token_hash=$2 and token_expires_at>now() and due_at is null
         returning false pending_confirmation,due_at,blocker",
    )
    .bind(user)
    .bind(hash_opaque_token(token.expose()))
    .bind(super::retention::ERASURE_GRACE_DAYS)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(invalid)?;
    discard_confirmation_mail(&mut tx, &identity.email).await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn cancel(state: &AppState, user: Uuid) -> Result<(), ApiError> {
    let mut tx = state.db.begin().await?;
    let identity = lock_identity(&mut tx, user).await?;
    let changed = sqlx::query(
        "delete from account_erasures where user_id=$1 and erased_at is null
         and (due_at is null or due_at>clock_timestamp() or blocker is not null)",
    )
    .bind(user)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed == 0
        && sqlx::query_scalar::<_, bool>(
            "select exists(select 1 from account_erasures where user_id=$1)",
        )
        .bind(user)
        .fetch_one(&mut *tx)
        .await?
    {
        return Err(conflict(
            "deletion_due",
            "The cancellation period has ended.",
        ));
    }
    discard_confirmation_mail(&mut tx, &identity.email).await?;
    tx.commit().await?;
    Ok(())
}

pub fn spawn_periodic(state: AppState) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(POLL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            if let Err(error) = erase_due(&state).await {
                tracing::error!(?error, "account erasure database step failed");
            }
            for _ in 0..8 {
                match purge_object(&state).await {
                    Ok(true) => {}
                    Ok(false) => break,
                    Err(error) => {
                        tracing::error!(?error, "account erasure storage step failed");
                        break;
                    }
                }
            }
        }
    });
}

pub async fn erase_due(state: &AppState) -> Result<bool, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    sqlx::query("set local lock_timeout='3s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("set local statement_timeout='60s'")
        .execute(&mut *tx)
        .await?;
    // Claim the account before touching its request row. The HTTP routes use the same order.
    let Some(user) = sqlx::query_scalar::<_, Uuid>(
        "select u.id from account_erasures r join users u on u.id=r.user_id
         where r.due_at<=now() and r.retry_at<=now() and r.erased_at is null
         order by r.due_at,r.user_id limit 1 for update of u skip locked",
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(false);
    };
    let eligible: Option<bool> = sqlx::query_scalar(
        "select true from account_erasures where user_id=$1 and due_at<=clock_timestamp()
         and retry_at<=clock_timestamp() and erased_at is null for update",
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?;
    if eligible.is_none() {
        return Ok(false);
    }
    if let Some(reason) = blocker(&mut tx, user).await? {
        sqlx::query("update account_erasures set blocker=$2,retry_at=now()+interval '1 hour' where user_id=$1")
            .bind(user).bind(reason).execute(&mut *tx).await?;
    } else {
        if !crate::analytics::refresh::lock(&mut tx).await? {
            return Ok(false);
        }
        let mut work = tx.begin().await?;
        let result = sqlx::query("select erase_account_data($1)")
            .bind(user)
            .execute(&mut *work)
            .await;
        if let Err(error) = result {
            work.rollback().await?;
            sqlx::query(
                "update account_erasures set retry_at=now()+interval '5 minutes' where user_id=$1",
            )
            .bind(user)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            return Err(error);
        }
        work.commit().await?;
        sqlx::query("update account_erasures set erased_at=now(),blocker=null where user_id=$1")
            .bind(user)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

pub async fn purge_object(state: &AppState) -> Result<bool, sqlx::Error> {
    let mut tx = state.db.begin().await?;
    // Serialize work per account, so multipart abort precedes deletion of the same source.
    let Some(user) = sqlx::query_scalar::<_, Uuid>(
        "select r.user_id from account_erasures r where r.erased_at is not null and r.completed_at is null
           and (exists(select 1 from account_erasure_objects o where o.user_id=r.user_id and o.retry_at<=now()
                    and (o.action='multipart' or not exists (select 1 from account_erasure_objects m
                        where m.user_id=o.user_id and m.action='multipart' and m.object_key=o.object_key)))
             or not exists(select 1 from account_erasure_objects o where o.user_id=r.user_id))
         order by r.erased_at,r.user_id limit 1 for update of r skip locked",
    ).fetch_optional(&mut *tx).await? else { return Ok(false); };
    let object = sqlx::query_as::<_, Object>(
        "select * from account_erasure_objects o where user_id=$1 and retry_at<=now()
         and (action='multipart' or not exists (select 1 from account_erasure_objects m
            where m.user_id=o.user_id and m.action='multipart' and m.object_key=o.object_key))
         order by id limit 1",
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(object) = object {
        let removed = tokio::time::timeout(STORAGE_DEADLINE, async {
            match object.action.as_str() {
                "multipart" => {
                    state
                        .store
                        .abort_multipart(&object.object_key, &object.upload_id)
                        .await
                }
                "prefix" => state
                    .store
                    .delete_prefix(&object.object_key)
                    .await
                    .map(|_| ()),
                _ => state.store.delete(&object.object_key).await,
            }
        })
        .await;
        if matches!(removed, Ok(Ok(()))) {
            sqlx::query("delete from account_erasure_objects where id=$1")
                .bind(object.id)
                .execute(&mut *tx)
                .await?;
        } else {
            tracing::warn!(account = %object.user_id, item = object.id, "account erasure object will retry");
            sqlx::query("update account_erasure_objects set retry_at=now()+interval '5 minutes' where id=$1")
                .bind(object.id).execute(&mut *tx).await?;
        }
    }
    sqlx::query(
        "update account_erasures r set completed_at=now() where user_id=$1
         and not exists(select 1 from account_erasure_objects o where o.user_id=r.user_id)",
    )
    .bind(user)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}
