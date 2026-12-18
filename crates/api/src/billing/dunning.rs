use std::time::Duration;

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::billing::emails;
use crate::plans::repo::GRACE_DAYS;
use crate::state::AppState;

/// Hourly. The stage a creator is in is worked out from the dates whenever it is read (`plans::repo`), so this job
/// decides nothing about access: it only tells the creator, once per stage, and keeps the stored status honest.
pub fn spawn_periodic(state: AppState) {
    if state.config.support_email.is_none() {
        tracing::warn!(
            "SUPPORT_EMAIL is not set: billing emails tell creators to reply to the message"
        );
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            if let Err(error) = run_once(&state).await {
                tracing::error!(%error, "billing reminders failed");
            }
        }
    });
}

#[derive(sqlx::FromRow)]
struct Lapsed {
    user_id: Uuid,
    email: String,
    name: String,
    plan_name: String,
    period_end: DateTime<Utc>,
    restricted: bool,
}

/// Sends the reminder each lapsed creator is due, once. Returns how many were sent. Running it again straight away
/// sends nothing, and a payment (which moves the period end) makes the next lapse a new occasion.
pub async fn run_once(state: &AppState) -> Result<usize, sqlx::Error> {
    let lapsed: Vec<Lapsed> = sqlx::query_as(
        "select s.user_id, u.email, u.name, p.name as plan_name, s.period_end, \
                s.period_end + make_interval(days => $1) <= now() as restricted \
         from creator_subscriptions s \
         join users u on u.id = s.user_id and u.erased_at is null \
         join plans p on p.id = s.plan_id \
         where s.status in ('active', 'past_due') and s.period_end is not null and s.period_end <= now() \
         order by s.period_end, s.user_id",
    )
    .bind(GRACE_DAYS)
    .fetch_all(&state.db)
    .await?;
    let mut sent = 0;
    for creator in lapsed {
        let kind = if creator.restricted {
            "access_restricted"
        } else {
            "payment_due"
        };
        let mut tx = state.db.begin().await?;
        let fresh = sqlx::query(
            "insert into billing_notices (user_id, kind, period_end) values ($1, $2, $3) on conflict do nothing",
        )
        .bind(creator.user_id)
        .bind(kind)
        .bind(creator.period_end)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if fresh == 1 {
            let mail = if creator.restricted {
                emails::access_restricted(
                    &creator.email,
                    &creator.name,
                    &creator.plan_name,
                    creator.period_end,
                    state.config.support_email.as_deref(),
                )
            } else {
                emails::payment_due(
                    &creator.email,
                    &creator.name,
                    &creator.plan_name,
                    creator.period_end,
                    GRACE_DAYS,
                    state.config.support_email.as_deref(),
                )
            };
            crate::outbox::enqueue_in(&mut tx, mail, chrono::Duration::days(14)).await?;
            sqlx::query(
                "update creator_subscriptions set status = 'past_due', updated_at = now() \
                 where user_id = $1 and status = 'active' and period_end = $2",
            )
            .bind(creator.user_id)
            .bind(creator.period_end)
            .execute(&mut *tx)
            .await?;
            sent += 1;
        }
        tx.commit().await?;
    }
    if sent > 0 {
        crate::outbox::kick(state);
    }
    Ok(sent)
}
