use chrono::{DateTime, Utc};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Debug, Serialize, ToSchema)]
pub struct PlanLimits {
    /// What the creator may keep, in bytes: their own limit if an operator set one, else the plan's, else the
    /// service's default.
    pub storage_bytes: i64,
    /// How many videos they may have at once. Absent when the plan sets no cap.
    pub videos: Option<i64>,
    /// People a workspace they started may hold, counting open invitations.
    pub workspace_people: i64,
    /// Viewer-seconds a month the plan includes, if it says. Reported against; never stops anyone watching.
    pub watch_seconds_monthly: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PlanUsage {
    pub storage_bytes: i64,
    pub videos: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PlanResponse {
    /// `starter`, `internal`, ...
    pub id: String,
    pub name: String,
    /// `trial`, `active` or `past_due` when a subscription counts; absent when the creator is on `starter` by default.
    pub status: Option<String>,
    /// When the trial or the paid period ends, if it does.
    pub ends_at: Option<DateTime<Utc>>,
    /// `trial`, `current`, `grace` (the paid period has ended; nothing is lost while the creator pays) or `restricted`
    /// (nothing new can be added until they do). Absent on `starter` by default.
    pub stage: Option<String>,
    /// When a paid period that has ended starts to restrict (`ends_at` plus the grace period). Absent on a trial, on
    /// `starter` and for a pilot with no end date.
    pub restricts_at: Option<DateTime<Utc>>,
    pub limits: PlanLimits,
    pub usage: PlanUsage,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PlanEnvelope {
    pub plan: PlanResponse,
}
