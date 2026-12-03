//! How long each kind of personal data is kept, in one place.
//!
//! The numbers a cleanup job uses are the constants here, so changing a period is one edit and the schedule below can
//! not drift from what runs. Rows that only the deployment can enforce (logs, backups) are listed too, with who owns
//! them, so nothing that holds personal data is left off the page. The same schedule is written out in
//! `docs/backend.md`; a test keeps the two in step.

/// Sign-in and security audit events, counted from the event.
pub const AUTH_EVENT_DAYS: i32 = 365;
/// A refresh session after its expiry, before the row is deleted.
pub const EXPIRED_SESSION_DAYS: i32 = 7;
/// A revoked refresh session, before the row is deleted.
pub const REVOKED_SESSION_DAYS: i32 = 1;
/// A one-time token (verification, reset, invitation) after it expired or was used.
pub const ONE_TIME_TOKEN_DAYS: i32 = 1;
/// A delivered or abandoned outbox row (its body is blanked at send, so only the address and subject remain).
pub const OUTBOX_DAYS: i32 = 7;
/// An ended playback session of a signed-in viewer. A share-link viewing is kept for `LINK_VIEWING_DAYS`.
pub const ENDED_SESSION_DAYS: i32 = crate::playback::service::KEEP_ENDED_DAYS;
pub const LINK_VIEWING_DAYS: i32 = 7;
/// Raw playback events, counted from their UTC day. Rollups are kept for as long as the same window.
pub const PLAYBACK_EVENT_DAYS: i32 = 90;
/// A deleted recording stays recoverable by support this long.
pub const DELETED_RECORDING_DAYS: i32 = crate::recordings::service::KEEP_DELETED_DAYS;
/// A personal-data export and its download link.
pub const EXPORT_DAYS: i32 = 7;
/// Time to cancel an account deletion after confirming it.
pub const ERASURE_GRACE_DAYS: i32 = 14;
/// Ordinary application logs. Kept by the deployment, not by this code.
pub const LOG_DAYS: i32 = 30;
/// Backups expire within this window, which is also how long a deleted account can still exist in one.
pub const BACKUP_DAYS: i32 = 35;

/// Where a rule is enforced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Enforced {
    /// By the code named here.
    Code(&'static str),
    /// By how the service is deployed. The deployment must be set to match, and the runbook says how.
    Deployment,
}

#[derive(Debug, Clone, Copy)]
pub struct Rule {
    /// What is kept. Written as it appears in the documentation table.
    pub data: &'static str,
    pub days: i32,
    /// When the clock starts.
    pub counted_from: &'static str,
    pub enforced: Enforced,
}

pub const SCHEDULE: &[Rule] = &[
    Rule {
        data: "Sign-in and security events",
        days: AUTH_EVENT_DAYS,
        counted_from: "the event",
        enforced: Enforced::Code("auth::repo::purge_expired"),
    },
    Rule {
        data: "Expired sign-in sessions",
        days: EXPIRED_SESSION_DAYS,
        counted_from: "expiry",
        enforced: Enforced::Code("auth::repo::purge_expired"),
    },
    Rule {
        data: "Revoked sign-in sessions",
        days: REVOKED_SESSION_DAYS,
        counted_from: "revocation",
        enforced: Enforced::Code("auth::repo::purge_expired"),
    },
    Rule {
        data: "One-time tokens",
        days: ONE_TIME_TOKEN_DAYS,
        counted_from: "expiry or use",
        enforced: Enforced::Code("auth::repo::purge_expired"),
    },
    Rule {
        data: "Outbox rows (body blanked at send)",
        days: OUTBOX_DAYS,
        counted_from: "send or failure",
        enforced: Enforced::Code("auth::repo::purge_expired"),
    },
    Rule {
        data: "Ended playback sessions",
        days: ENDED_SESSION_DAYS,
        counted_from: "the end",
        enforced: Enforced::Code("playback::repo::sweep"),
    },
    Rule {
        data: "Share-link viewings",
        days: LINK_VIEWING_DAYS,
        counted_from: "the end",
        enforced: Enforced::Code("playback::repo::sweep"),
    },
    Rule {
        data: "Raw playback events",
        days: PLAYBACK_EVENT_DAYS,
        counted_from: "their UTC day",
        enforced: Enforced::Code("playback::events::maintain_partitions"),
    },
    Rule {
        data: "Deleted recordings",
        days: DELETED_RECORDING_DAYS,
        counted_from: "deletion",
        enforced: Enforced::Code("recordings::service::purge_deleted"),
    },
    Rule {
        data: "Personal data exports",
        days: EXPORT_DAYS,
        counted_from: "the request",
        enforced: Enforced::Code("privacy::exports"),
    },
    Rule {
        data: "Account deletion grace",
        days: ERASURE_GRACE_DAYS,
        counted_from: "confirmation",
        enforced: Enforced::Code("privacy::erasure"),
    },
    Rule {
        data: "Application logs",
        days: LOG_DAYS,
        counted_from: "the entry",
        enforced: Enforced::Deployment,
    },
    Rule {
        data: "Backups",
        days: BACKUP_DAYS,
        counted_from: "the backup",
        enforced: Enforced::Deployment,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_has_a_positive_period_and_a_name_nobody_else_uses() {
        let mut seen = std::collections::HashSet::new();
        for rule in SCHEDULE {
            assert!(rule.days > 0, "{} has no period", rule.data);
            assert!(seen.insert(rule.data), "{} is listed twice", rule.data);
        }
    }

    #[test]
    fn the_periods_that_other_modules_own_are_the_ones_listed() {
        assert_eq!(ENDED_SESSION_DAYS, 90);
        assert_eq!(DELETED_RECORDING_DAYS, 30);
        assert!(
            PLAYBACK_EVENT_DAYS >= 90
                && PLAYBACK_EVENT_DAYS == crate::analytics::refresh::HISTORY_DAYS as i32,
            "raw playback events and the rollups that summarise them keep the same window"
        );
    }

    /// The written schedule (`docs/backend.md`) has a row for every rule and the number in it.
    #[test]
    fn the_documentation_lists_every_rule_with_its_period() {
        let docs = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/backend.md"
        ))
        .expect("docs/backend.md");
        for rule in SCHEDULE {
            let row = docs
                .lines()
                .find(|line| line.starts_with('|') && line.contains(rule.data))
                .unwrap_or_else(|| {
                    panic!("docs/backend.md has no retention row for {:?}", rule.data)
                });
            assert!(
                row.contains(&format!("| {} days |", rule.days))
                    || row.contains(&format!("| {} day |", rule.days)),
                "the documented period for {:?} is not {} days: {row}",
                rule.data,
                rule.days
            );
        }
    }
}
