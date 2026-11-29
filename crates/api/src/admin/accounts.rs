use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{PgExecutor, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;
use zeno_core::model::Role;

use crate::auth::{extractor::AuthUser, repo, revocation, service};
use crate::cursor::{self, TimeCursor};
use crate::error::{ApiError, FieldError};
use crate::state::AppState;

use super::{audit, conflict, missing, reason};

#[derive(sqlx::FromRow, Serialize, ToSchema)]
pub struct AdminUser {
    id: Uuid,
    name: String,
    masked_email: Option<String>,
    role: Role,
    verified: bool,
    suspension: Option<String>,
    created_at: DateTime<Utc>,
}

const USER_FIELDS: &str =
    "id,name,case when email is not null then left(email,1)||'***@'||split_part(email,'@',2)
                         end as masked_email,role,email_verified_at is not null as verified,
                         suspension_kind as suspension,created_at";

#[derive(Serialize, ToSchema)]
pub struct AdminDirectory {
    users: Vec<AdminUser>,
    next_cursor: Option<String>,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub struct AdminAccount {
    #[sqlx(flatten)]
    user: AdminUser,
    courses: i64,
    enrollments: i64,
    signed_in_devices: i64,
    risk_score: Option<i32>,
}

#[derive(Deserialize, Copy, Clone, PartialEq, Eq, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AccountAction {
    Suspend,
    Ban,
    Restore,
    ForceSignOut,
    ResendVerification,
    OpenView,
}

impl AccountAction {
    fn audit_label(self) -> &'static str {
        match self {
            Self::Suspend => "user.suspend",
            Self::Ban => "user.ban",
            Self::Restore => "user.restore",
            Self::ForceSignOut => "user.force_sign_out",
            Self::ResendVerification => "user.resend_verification",
            Self::OpenView => "account_view.open",
        }
    }
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AccountActionRequest {
    pub action: AccountAction,
    pub reason: String,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub struct AccountViewGrant {
    id: Uuid,
    expires_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct AccountActionResult {
    view: Option<AccountViewGrant>,
}

#[derive(Serialize, ToSchema)]
pub struct AccountView {
    expires_at: DateTime<Utc>,
    account: AdminAccount,
    courses: Vec<AccountViewCourse>,
}

#[derive(Serialize, sqlx::FromRow, ToSchema)]
pub struct AccountViewCourse {
    id: Uuid,
    title: String,
    relationship: String,
    status: String,
}

pub(super) async fn directory(
    db: &PgPool,
    q: Option<String>,
    after: Option<TimeCursor>,
) -> Result<AdminDirectory, ApiError> {
    let q = q.as_deref().unwrap_or_default().trim();
    if q.chars().count() > 120 || q.chars().any(char::is_control) {
        return Err(ApiError::validation(vec![FieldError::new(
            "q",
            "Use up to 120 printable characters.",
        )]));
    }
    let pattern = format!(
        "%{}%",
        q.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let rows: Vec<AdminUser> = sqlx::query_as(&format!(
        "select {USER_FIELDS} from users
         where ($1::text is null or name ilike $1 or email ilike $1 or id=$2)
           and ($3::timestamptz is null or (created_at,id)<($3,$4))
         order by created_at desc,id desc limit 26"
    ))
    .bind((!q.is_empty()).then_some(pattern))
    .bind(Uuid::parse_str(q).ok())
    .bind(after.map(|c| c.created_at))
    .bind(after.map(|c| c.id))
    .fetch_all(db)
    .await?;
    let (users, next) = cursor::paginate(rows, 25, |u| TimeCursor {
        created_at: u.created_at,
        id: u.id,
    });
    Ok(AdminDirectory {
        users,
        next_cursor: next.map(TimeCursor::encode),
    })
}

pub(super) async fn account(
    db: impl PgExecutor<'_>,
    id: Uuid,
    include_risk: bool,
) -> Result<AdminAccount, ApiError> {
    sqlx::query_as(&format!(
        "select {USER_FIELDS},
           (select count(*) from courses where creator_id=u.id and deleted_at is null) as courses,
           (select count(*) from enrollments where user_id=u.id and revoked_at is null and (expires_at is null or expires_at>now())) as enrollments,
           (select count(distinct family_id) from sessions where user_id=u.id and revoked_at is null and expires_at>now() and absolute_expires_at>now()) as signed_in_devices,
           case when $2 then account_playback_risk(u.id,null) end as risk_score
         from users u where id=$1"
    )).bind(id).bind(include_risk).fetch_optional(db).await?.ok_or_else(missing)
}

pub(super) async fn action(
    state: &AppState,
    operator: &AuthUser,
    target: Uuid,
    input: AccountActionRequest,
) -> Result<AccountActionResult, ApiError> {
    if input.action != AccountAction::OpenView {
        operator.require_role(&[Role::Admin])?;
    }
    let note = reason(&input.reason)?;
    let mut tx = state.db.begin().await?;
    let (role,email,verified,suspension): (Role, Option<String>, bool, Option<String>) = sqlx::query_as(
        "select role,email,email_verified_at is not null,suspension_kind from users where id=$1 for no key update",
    ).bind(target).fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
    if target == operator.id || !matches!(role, Role::Student | Role::Creator) {
        return Err(ApiError::forbidden(
            "protected_account",
            "Use a separate operator process for staff accounts.",
        ));
    }
    let mut view = None;
    let mut families = Vec::new();
    let mut mail = false;
    match input.action {
        AccountAction::Suspend | AccountAction::Ban => {
            let kind = if input.action == AccountAction::Ban {
                "banned"
            } else {
                "suspended"
            };
            if suspension.as_deref() == Some("banned") && kind == "suspended" {
                return Err(conflict("Restore the ban before applying a suspension."));
            }
            sqlx::query("update users set suspended_at=coalesce(suspended_at,now()),suspension_kind=$2,updated_at=now() where id=$1")
                .bind(target).bind(kind).execute(&mut *tx).await?;
            families = end_access(&mut tx, target, "access_revoked").await?;
        }
        AccountAction::Restore => {
            sqlx::query("update users set suspended_at=null,suspension_kind=null,updated_at=now() where id=$1")
                .bind(target).execute(&mut *tx).await?;
        }
        AccountAction::ForceSignOut => {
            families = end_access(&mut tx, target, "stopped").await?;
        }
        AccountAction::ResendVerification => {
            if verified || suspension.is_some() {
                return Err(conflict(
                    "Verification can be sent to an unverified, unrestricted account.",
                ));
            }
            let email = email
                .as_deref()
                .ok_or_else(|| conflict("This account has no email address."))?;
            let recent: bool = sqlx::query_scalar(
                "select exists(select 1 from admin_audit where target=$1 and action='user.resend_verification'
                               and created_at>now()-interval '5 minutes')",
            ).bind(target.to_string()).fetch_one(&mut *tx).await?;
            if recent {
                return Err(conflict(
                    "Verification was recently sent. Try again in five minutes.",
                ));
            }
            service::queue_verification(&mut tx, state, target, email).await?;
            mail = true;
        }
        AccountAction::OpenView => {
            view = Some(
                sqlx::query_as(
                    "insert into admin_account_views(actor_id,actor_session_id,user_id,expires_at)
                 values($1,$2,$3,now()+interval '10 minutes') returning id,expires_at",
                )
                .bind(operator.id)
                .bind(operator.session_id)
                .bind(target)
                .fetch_one(&mut *tx)
                .await?,
            );
        }
    }
    audit(
        &mut tx,
        operator.id,
        input.action.audit_label(),
        &target.to_string(),
        note,
    )
    .await?;
    tx.commit().await?;
    for family in families {
        revocation::mark_revoked(&*state.counters, family).await;
    }
    if mail {
        crate::outbox::kick(state);
    }
    Ok(AccountActionResult { view })
}

async fn end_access(
    db: &mut sqlx::PgConnection,
    user: Uuid,
    end_reason: &str,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let families = repo::revoke_user_sessions(&mut *db, user).await?;
    crate::playback::repo::end_all_for_user(&mut *db, user, end_reason).await?;
    Ok(families)
}

pub(super) async fn view(
    db: &PgPool,
    operator: &AuthUser,
    id: Uuid,
) -> Result<AccountView, ApiError> {
    let mut tx = db.begin().await?;
    sqlx::query("set transaction isolation level repeatable read read only")
        .execute(&mut *tx)
        .await?;
    let (target,expires_at) = sqlx::query_as(
        "select v.user_id,v.expires_at from admin_account_views v
         join sessions issued on issued.id=v.actor_session_id
         join sessions current_session on current_session.id=$3 and current_session.family_id=issued.family_id
         where v.id=$1 and v.actor_id=$2 and v.closed_at is null and v.expires_at>now()",
    ).bind(id).bind(operator.id).bind(operator.session_id).fetch_optional(&mut *tx).await?.ok_or_else(missing)?;
    let account = account(&mut *tx, target, false).await?;
    let courses = sqlx::query_as(
        "select c.id,c.title,'owner' as relationship,c.status::text as status
         from courses c where c.creator_id=$1 and c.deleted_at is null
         union all
         select c.id,c.title,'enrolled' as relationship,
                case when e.revoked_at is not null then 'revoked'
                     when e.expires_at<=now() then 'expired' else 'active' end as status
         from enrollments e join courses c on c.id=e.course_id
         where e.user_id=$1 and c.deleted_at is null
         order by title,id,relationship limit 25",
    )
    .bind(target)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(AccountView {
        expires_at,
        account,
        courses,
    })
}

pub(super) async fn close_view(db: &PgPool, operator: &AuthUser, id: Uuid) -> Result<(), ApiError> {
    let mut tx = db.begin().await?;
    let target: Option<Uuid> = sqlx::query_scalar(
        "update admin_account_views v set closed_at=now() from sessions issued,sessions current_session
         where v.id=$1 and v.actor_id=$2 and v.closed_at is null
           and issued.id=v.actor_session_id and current_session.id=$3 and issued.family_id=current_session.family_id
         returning v.user_id",
    ).bind(id).bind(operator.id).bind(operator.session_id).fetch_optional(&mut *tx).await?;
    if let Some(target) = target {
        audit(
            &mut tx,
            operator.id,
            "account_view.close",
            &target.to_string(),
            "Closed read-only account view.",
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}
