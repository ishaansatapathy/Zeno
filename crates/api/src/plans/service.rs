use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::plans::repo::{self, PlanRow};

/// What a plan limits. `None` is "the plan does not say": the service's own default applies (the configured storage
/// quota, no cap on videos, the workspace's fixed maximum), which is exactly what everyone had before plans existed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Limits {
    pub storage_bytes: Option<i64>,
    pub videos: Option<i64>,
    pub workspace_people: Option<i64>,
    /// Viewer-seconds a month. Reported against (alerts), never enforced.
    pub watch_seconds_monthly: Option<i64>,
}

impl Limits {
    /// A creator who is overdue past the grace period can add nothing new: no upload, no video, no invitation.
    /// Everything they already have, and everything their viewers do, carries on.
    pub const RESTRICTED: Limits = Limits {
        storage_bytes: Some(0),
        videos: Some(0),
        workspace_people: Some(0),
        watch_seconds_monthly: None,
    };

    /// Reads the plan's JSON. The database refuses a plan with a negative or fractional limit (migration 0047), so a
    /// value that is not a whole number at least zero can only be an absent one, and means "not said".
    pub fn from_json(value: &Value) -> Self {
        let get = |key: &str| value.get(key).and_then(Value::as_i64).filter(|n| *n >= 0);
        Self {
            storage_bytes: get("storage_bytes"),
            videos: get("videos"),
            workspace_people: get("workspace_people"),
            watch_seconds_monthly: get("watch_seconds_monthly"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub id: String,
    pub name: String,
    pub limits: Limits,
    pub status: Option<String>,
    pub ends_at: Option<DateTime<Utc>>,
    /// See `PlanRow::stage`.
    pub stage: Option<String>,
}

impl From<PlanRow> for Plan {
    fn from(row: PlanRow) -> Self {
        let limits = if row.stage.as_deref() == Some("restricted") {
            Limits::RESTRICTED
        } else {
            Limits::from_json(&row.limits)
        };
        Self {
            limits,
            id: row.id,
            name: row.name,
            status: row.status,
            ends_at: row.ends_at,
            stage: row.stage,
        }
    }
}

impl Plan {
    /// What applies when no plan can be found (the account is gone, or `starter` was removed): the defaults, so
    /// nobody is locked out of anything they could do yesterday.
    fn fallback() -> Self {
        Self {
            id: "starter".into(),
            name: "Starter".into(),
            limits: Limits::default(),
            status: None,
            ends_at: None,
            stage: None,
        }
    }
}

pub async fn current<'e>(db: impl PgExecutor<'e>, user_id: Uuid) -> Result<Plan, sqlx::Error> {
    Ok(repo::current(db, user_id)
        .await?
        .map_or_else(Plan::fallback, Plan::from))
}

pub async fn for_workspace<'e>(
    db: impl PgExecutor<'e>,
    workspace_id: Uuid,
) -> Result<Plan, sqlx::Error> {
    Ok(repo::current_for_workspace(db, workspace_id)
        .await?
        .map_or_else(Plan::fallback, Plan::from))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_plan_says_only_what_it_limits() {
        assert_eq!(Limits::from_json(&json!({})), Limits::default());
        let limits =
            Limits::from_json(&json!({"videos": 3, "storage_bytes": 0, "flags": {"live": true}}));
        assert_eq!(limits.videos, Some(3));
        assert_eq!(
            limits.storage_bytes,
            Some(0),
            "zero is a limit, not an absence"
        );
        assert_eq!(limits.workspace_people, None);
    }

    #[test]
    fn a_creator_past_the_grace_period_can_add_nothing_and_nobody_else_is_touched() {
        let row = |stage: &str| PlanRow {
            id: "pro".into(),
            name: "Pro".into(),
            limits: json!({"videos": 50, "storage_bytes": 1000}),
            status: Some("active".into()),
            ends_at: None,
            stage: Some(stage.into()),
        };
        for stage in ["trial", "current", "grace"] {
            assert_eq!(
                Plan::from(row(stage)).limits.videos,
                Some(50),
                "{stage} keeps the plan's own limits"
            );
        }
        let restricted = Plan::from(row("restricted")).limits;
        assert_eq!(restricted, Limits::RESTRICTED);
        assert_eq!(
            (
                restricted.videos,
                restricted.storage_bytes,
                restricted.workspace_people
            ),
            (Some(0), Some(0), Some(0))
        );
    }

    #[test]
    fn a_value_that_is_not_a_whole_number_at_least_zero_is_not_a_limit() {
        // The database refuses these; if one got through, the safe reading is "not said", never a lockout of 0.
        for bad in [
            json!({"videos": -1}),
            json!({"videos": 1.5}),
            json!({"videos": "3"}),
            json!({"videos": null}),
        ] {
            assert_eq!(Limits::from_json(&bad).videos, None, "{bad}");
        }
    }
}
