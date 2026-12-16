use chrono::{DateTime, Utc};
use sqlx::PgExecutor;
use uuid::Uuid;

#[derive(Debug, sqlx::FromRow)]
pub struct PlanRow {
    pub id: String,
    pub name: String,
    pub limits: serde_json::Value,
    /// `None` for a creator on `starter` because they have no subscription that counts.
    pub status: Option<String>,
    pub ends_at: Option<DateTime<Utc>>,
}

/// The plan a creator is on right now. A subscription counts while it is a trial that has not ended, or active or
/// past due and not past its period; anything else (none, a cancelled one, a trial or period that has ended) is
/// `starter`. Nothing here deletes or changes anything: a plan that stops counting only changes what the next upload
/// is told.
pub async fn current<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Option<PlanRow>, sqlx::Error> {
    sqlx::query_as(
        "select p.id, p.name, p.limits, s.status::text as status, \
                case when s.status = 'trial' then s.trial_ends_at else s.period_end end as ends_at \
         from users u \
         left join creator_subscriptions s on s.user_id = u.id \
              and ((s.status in ('active', 'past_due') and (s.period_end is null or s.period_end > now())) \
                   or (s.status = 'trial' and s.trial_ends_at > now())) \
         join plans p on p.id = coalesce(s.plan_id, 'starter') \
         where u.id = $1",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await
}

/// The plan of the person who first owned a workspace: the one whose plan sets how many people it may hold.
pub async fn current_for_workspace<'e>(
    db: impl PgExecutor<'e>,
    workspace_id: Uuid,
) -> Result<Option<PlanRow>, sqlx::Error> {
    sqlx::query_as(
        "select p.id, p.name, p.limits, s.status::text as status, \
                case when s.status = 'trial' then s.trial_ends_at else s.period_end end as ends_at \
         from (select user_id from workspace_members \
               where workspace_id = $1 and role = 'owner' \
               order by joined_at, user_id limit 1) o \
         left join creator_subscriptions s on s.user_id = o.user_id \
              and ((s.status in ('active', 'past_due') and (s.period_end is null or s.period_end > now())) \
                   or (s.status = 'trial' and s.trial_ends_at > now())) \
         join plans p on p.id = coalesce(s.plan_id, 'starter')",
    )
    .bind(workspace_id)
    .fetch_optional(db)
    .await
}
