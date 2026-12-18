use chrono::{DateTime, Utc};
use sqlx::PgExecutor;
use uuid::Uuid;

/// Days a paid period may be overdue before the creator is restricted (see docs/runbooks/billing.md).
pub const GRACE_DAYS: i32 = 7;

#[derive(Debug, sqlx::FromRow)]
pub struct PlanRow {
    pub id: String,
    pub name: String,
    pub limits: serde_json::Value,
    /// `None` for a creator on `starter` because they have no subscription that counts.
    pub status: Option<String>,
    pub ends_at: Option<DateTime<Utc>>,
    /// Where the subscription stands against the clock: `trial`, `current`, `grace` (the period has ended, the creator
    /// has `GRACE_DAYS` to pay and loses nothing meanwhile) or `restricted` (nothing new can be added until paid).
    /// Worked out from the dates every time it is read, so it is right even if no job has run.
    pub stage: Option<String>,
}

/// A subscription counts while it is a trial that has not ended, or active or past due. One that is past its period
/// does not stop counting: it goes through `grace` to `restricted`, which only limits what can be ADDED. A cancelled
/// one, and a trial that has ended, do not count: the creator is on `starter`. Nothing here deletes or changes anything.
const COLUMNS: &str = "select p.id, p.name, p.limits, s.status::text as status, \
        case when s.status = 'trial' then s.trial_ends_at else s.period_end end as ends_at, \
        case when s.user_id is null then null \
             when s.status = 'trial' then 'trial' \
             when s.period_end is null or s.period_end > now() then 'current' \
             when s.period_end + make_interval(days => $2) > now() then 'grace' \
             else 'restricted' end as stage";
const COUNTS: &str =
    "(s.status in ('active', 'past_due') or (s.status = 'trial' and s.trial_ends_at > now()))";

/// The plan a creator is on right now.
pub async fn current<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Option<PlanRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{COLUMNS} from users u \
         left join creator_subscriptions s on s.user_id = u.id and {COUNTS} \
         join plans p on p.id = coalesce(s.plan_id, 'starter') \
         where u.id = $1"
    ))
    .bind(user_id)
    .bind(GRACE_DAYS)
    .fetch_optional(db)
    .await
}

/// The plan of the person who first owned a workspace: the one whose plan sets how many people it may hold.
pub async fn current_for_workspace<'e>(
    db: impl PgExecutor<'e>,
    workspace_id: Uuid,
) -> Result<Option<PlanRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "{COLUMNS} from (select user_id from workspace_members \
               where workspace_id = $1 and role = 'owner' \
               order by joined_at, user_id limit 1) o \
         left join creator_subscriptions s on s.user_id = o.user_id and {COUNTS} \
         join plans p on p.id = coalesce(s.plan_id, 'starter')"
    ))
    .bind(workspace_id)
    .bind(GRACE_DAYS)
    .fetch_optional(db)
    .await
}
