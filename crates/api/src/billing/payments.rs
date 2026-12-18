use chrono::{DateTime, Duration, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::{ApiError, FieldError};

/// Furthest ahead a payment may say it covers: a long way, but not a typo that gives someone a plan for ever.
pub const MAX_PERIOD_DAYS: i64 = 400;
const MAX_AMOUNT_PAISE: i64 = 10_000_000_000;

pub struct Payment<'a> {
    pub user_id: Uuid,
    pub plan_id: &'a str,
    pub amount_paise: i64,
    pub reference: &'a str,
    pub paid_through: DateTime<Utc>,
    pub recorded_by: Uuid,
}

fn invalid(field: &'static str, message: &'static str) -> ApiError {
    ApiError::validation(vec![FieldError::new(field, message)])
}

fn conflict(code: &'static str, message: &'static str) -> ApiError {
    ApiError::Http {
        status: axum::http::StatusCode::CONFLICT,
        code,
        message: message.into(),
    }
}

/// Checks what can be checked without the database.
pub fn validate(payment: &Payment<'_>, now: DateTime<Utc>) -> Result<(), ApiError> {
    if !(0..=MAX_AMOUNT_PAISE).contains(&payment.amount_paise) {
        return Err(invalid(
            "amount_paise",
            "Enter an amount in paise, from 0 up to 10,00,00,000 rupees.",
        ));
    }
    let reference = payment.reference;
    if reference.trim() != reference
        || reference.is_empty()
        || reference.chars().count() > 120
        || reference.chars().any(char::is_control)
    {
        return Err(invalid("reference", "Enter the receipt or transfer reference: 1 to 120 printable characters, no spaces at either end."));
    }
    if payment.paid_through <= now {
        return Err(invalid(
            "paid_through",
            "The period the payment covers must end in the future.",
        ));
    }
    if payment.paid_through > now + Duration::days(MAX_PERIOD_DAYS) {
        return Err(invalid(
            "paid_through",
            "A payment can cover at most 400 days from now.",
        ));
    }
    Ok(())
}

/// Records a payment and makes the creator `active` on the plan until the date it covers, ending any dunning: in the
/// caller's transaction, so staff's audit record is written with it or not at all. The creator's account is locked, so a
/// payment and an upload that arrive together see one another. A reference is accepted once per creator: sending it again
/// is a 409, never a second payment.
pub async fn record(db: &mut PgConnection, payment: &Payment<'_>) -> Result<(), ApiError> {
    validate(payment, Utc::now())?;
    if !crate::quota::repo::lock(&mut *db, payment.user_id).await? {
        return Err(ApiError::Http {
            status: axum::http::StatusCode::NOT_FOUND,
            code: "not_found",
            message: "No such creator.".into(),
        });
    }
    let assignable: Option<bool> = sqlx::query_scalar("select assignable from plans where id = $1")
        .bind(payment.plan_id)
        .fetch_optional(&mut *db)
        .await?;
    match assignable {
        None => return Err(invalid("plan_id", "There is no such plan.")),
        Some(false) => return Err(invalid("plan_id", "That plan cannot be assigned yet.")),
        Some(true) => {}
    }
    let inserted = sqlx::query(
        "insert into creator_payments (user_id, plan_id, amount_paise, method, reference, paid_through, recorded_by) \
         values ($1, $2, $3, 'manual', $4, $5, $6) on conflict (user_id, reference) do nothing",
    )
    .bind(payment.user_id)
    .bind(payment.plan_id)
    .bind(payment.amount_paise)
    .bind(payment.reference)
    .bind(payment.paid_through)
    .bind(payment.recorded_by)
    .execute(&mut *db)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Err(conflict(
            "payment_already_recorded",
            "A payment with that reference is already recorded for this creator.",
        ));
    }
    // A period that is still running when the next payment arrives keeps its start; a lapsed one begins again now.
    sqlx::query(
        "insert into creator_subscriptions (user_id, plan_id, status, period_start, period_end) \
         values ($1, $2, 'active', now(), $3) \
         on conflict (user_id) do update set plan_id = excluded.plan_id, status = 'active', trial_ends_at = null, \
              period_end = excluded.period_end, updated_at = now(), \
              period_start = case when creator_subscriptions.period_end is null or creator_subscriptions.period_end <= now() \
                                  then now() else creator_subscriptions.period_start end",
    )
    .bind(payment.user_id)
    .bind(payment.plan_id)
    .bind(payment.paid_through)
    .execute(&mut *db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payment(amount: i64, reference: &str, through: DateTime<Utc>) -> Payment<'_> {
        Payment {
            user_id: Uuid::nil(),
            plan_id: "internal",
            amount_paise: amount,
            reference,
            paid_through: through,
            recorded_by: Uuid::nil(),
        }
    }

    #[test]
    fn a_payment_must_be_a_sane_amount_for_a_period_still_to_come() {
        let now = Utc::now();
        let ahead = now + Duration::days(30);
        assert!(
            validate(&payment(0, "UTR1", ahead), now).is_ok(),
            "a waived month is a payment of nothing"
        );
        assert!(validate(&payment(99_900, "UTR1", ahead), now).is_ok());
        assert!(validate(&payment(-1, "UTR1", ahead), now).is_err());
        assert!(validate(&payment(MAX_AMOUNT_PAISE + 1, "UTR1", ahead), now).is_err());
        assert!(
            validate(&payment(1, "UTR1", now), now).is_err(),
            "covering nothing"
        );
        assert!(validate(&payment(1, "UTR1", now - Duration::days(1)), now).is_err());
        assert!(validate(&payment(1, "UTR1", now + Duration::days(401)), now).is_err());
        assert!(validate(&payment(1, "UTR1", now + Duration::days(400)), now).is_ok());
    }

    #[test]
    fn a_reference_is_one_printable_line() {
        let now = Utc::now();
        let ahead = now + Duration::days(30);
        for bad in ["", " UTR1", "UTR1 ", "UT\nR1", "UT\tR1", &"x".repeat(121)] {
            assert!(validate(&payment(1, bad, ahead), now).is_err(), "{bad:?}");
        }
        assert!(validate(&payment(1, &"x".repeat(120), ahead), now).is_ok());
        assert!(
            validate(&payment(1, "UPI 4821 7766", ahead), now).is_ok(),
            "inner spaces are fine"
        );
    }
}
