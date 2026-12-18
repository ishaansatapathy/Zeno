use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use utoipa::ToSchema;
use uuid::Uuid;
use zeno_core::model::Role;

use crate::auth::extractor::AuthUser;
use crate::error::{ApiError, FieldError};

use super::{audit, conflict, missing, reason};

#[derive(Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConsoleSection {
    Orders,
    Webhooks,
    Jobs,
    Live,
    Videos,
    Flags,
    Audit,
}

#[derive(sqlx::FromRow, Serialize, ToSchema)]
pub struct ConsoleRow {
    id: String,
    label: String,
    detail: String,
    status: String,
    recorded_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct ConsolePage {
    rows: Vec<ConsoleRow>,
    next: Option<u32>,
}

const ORDERS: &str = "select o.id::text as id,c.title as label,
    o.currency||' '||round(o.amount_paise::numeric/100,2)::text as detail,
    (case when o.status in ('created','pending') and o.expires_at<=now()
          then 'expired' else o.status::text end) as status,o.created_at as recorded_at
    from orders o join courses c on c.id=o.course_id";
const WEBHOOKS: &str = "select id::text as id,event_type as label,provider||' · '||outcome as detail,
    case when reviewed_at is null then 'Needs review' else 'Reviewed' end as status,received_at as recorded_at
    from webhook_events where needs_review";
const JOBS: &str = "select id::text as id,kind as label,
    attempts::text||' / '||max_attempts::text||' attempts' as detail,
    case when failed_at is not null then 'Failed' when completed_at is not null then 'Completed'
         when locked_until>now() then 'Running' else 'Queued' end as status,created_at as recorded_at
    from jobs";
const LIVE: &str = "select l.id::text as id,c.title as label,'Course '||c.id::text as detail,
    l.state::text as status,l.scheduled_at as recorded_at
    from live_sessions l join courses c on c.id=l.course_id";
const VIDEOS: &str = "select id::text as id,title as label,'Owner '||owner_id::text as detail,
    status::text as status,created_at as recorded_at from videos where deleted_at is null";
const FLAGS: &str = "select key as id,key as label,'Changed by '||changed_by::text as detail,
    case when enabled then 'Enabled' else 'Disabled' end as status,updated_at as recorded_at from flags";
const AUDIT: &str = "select id::text as id,action as label,reason as detail,
    'Actor '||actor_id::text||' · Target '||target as status,created_at as recorded_at from admin_audit";

pub(super) async fn list(
    db: &PgPool,
    actor: &AuthUser,
    section: ConsoleSection,
    offset: u32,
) -> Result<ConsolePage, ApiError> {
    let select = match section {
        ConsoleSection::Orders => ORDERS,
        ConsoleSection::Webhooks => WEBHOOKS,
        ConsoleSection::Jobs => JOBS,
        ConsoleSection::Live => LIVE,
        ConsoleSection::Videos => VIDEOS,
        ConsoleSection::Flags => FLAGS,
        ConsoleSection::Audit => {
            actor.require_role(&[Role::Admin])?;
            AUDIT
        }
    };
    if offset > 10_000 {
        return Err(ApiError::validation(vec![FieldError::new(
            "offset",
            "Enter an offset up to 10000.",
        )]));
    }
    let mut rows: Vec<ConsoleRow> = sqlx::query_as(&format!(
        "select * from ({select}) entries order by recorded_at desc,id desc limit 26 offset $1"
    ))
    .bind(i64::from(offset))
    .fetch_all(db)
    .await?;
    let next = (rows.len() > 25 && offset <= 9975).then_some(offset + 25);
    rows.truncate(25);
    Ok(ConsolePage { rows, next })
}

#[derive(sqlx::FromRow, Serialize, ToSchema)]
pub struct ConsoleOrder {
    id: Uuid,
    course_id: Uuid,
    user_id: Uuid,
    amount_paise: i64,
    currency: String,
    status: String,
    created_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow, Serialize, ToSchema)]
pub struct ConsoleOrderEvent {
    id: Uuid,
    label: String,
    status: String,
    recorded_at: DateTime<Utc>,
}

#[derive(Serialize, ToSchema)]
pub struct ConsoleOrderDetail {
    order: ConsoleOrder,
    payments: Vec<ConsoleOrderEvent>,
    webhooks: Vec<ConsoleOrderEvent>,
}

pub(super) async fn order(db: &PgPool, id: Uuid) -> Result<ConsoleOrderDetail, ApiError> {
    let order=sqlx::query_as(
        "select id,course_id,user_id,amount_paise,currency,status::text as status,created_at from orders where id=$1"
    ).bind(id).fetch_optional(db).await?.ok_or_else(missing)?;
    let payments=sqlx::query_as(
        "select id,amount_paise::text||' paise' as label,status::text as status,created_at as recorded_at
         from payments where order_id=$1 order by created_at desc,id desc limit 25"
    ).bind(id).fetch_all(db).await?;
    let webhooks = sqlx::query_as(
        "select id,event_type as label,outcome as status,received_at as recorded_at
         from webhook_events where order_id=$1 order by received_at desc,id desc limit 25",
    )
    .bind(id)
    .fetch_all(db)
    .await?;
    Ok(ConsoleOrderDetail {
        order,
        payments,
        webhooks,
    })
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PayloadSource {
    Payment,
    Webhook,
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PayloadRequest {
    pub source: PayloadSource,
    pub event_id: Uuid,
    pub reason: String,
}

#[derive(Serialize, ToSchema)]
pub struct ConsolePayload {
    payload: Value,
}

pub(super) async fn payload(
    db: &PgPool,
    actor: Uuid,
    order: Uuid,
    body: PayloadRequest,
) -> Result<ConsolePayload, ApiError> {
    let note = reason(&body.reason)?;
    let mut tx = db.begin().await?;
    let (label, select) = match body.source {
        PayloadSource::Payment => (
            "payment",
            "select raw_event from payments where order_id=$1 and id=$2",
        ),
        PayloadSource::Webhook => (
            "webhook",
            "select payload from webhook_events where order_id=$1 and id=$2",
        ),
    };
    let payload = sqlx::query_scalar(select)
        .bind(order)
        .bind(body.event_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(missing)?;
    audit(
        &mut tx,
        actor,
        "order.payload_view",
        &format!("{order}/{label}/{}", body.event_id),
        note,
    )
    .await?;
    tx.commit().await?;
    Ok(ConsolePayload { payload })
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PaymentRequest {
    /// The plan the payment is for; it must be one that can be assigned.
    pub plan_id: String,
    /// What was received, in paise (0 records a waived period).
    pub amount_paise: i64,
    /// The receipt or transfer reference. The same one is accepted once per creator.
    pub reference: String,
    /// The end of the period the payment covers: in the future, at most 400 days ahead.
    pub paid_through: DateTime<Utc>,
    pub reason: String,
}

/// Records a payment from a creator and makes them active on the plan until `paid_through`. One transaction with the
/// audit record.
pub(super) async fn record_payment(
    db: &PgPool,
    actor: Uuid,
    creator: Uuid,
    body: PaymentRequest,
) -> Result<(), ApiError> {
    let note = reason(&body.reason)?;
    let mut tx = db.begin().await?;
    crate::billing::payments::record(
        &mut tx,
        &crate::billing::payments::Payment {
            user_id: creator,
            plan_id: &body.plan_id,
            amount_paise: body.amount_paise,
            reference: &body.reference,
            paid_through: body.paid_through,
            recorded_by: actor,
        },
    )
    .await?;
    audit(
        &mut tx,
        actor,
        "billing.payment_recorded",
        &format!("{creator}/{}", body.reference),
        note,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn take_down(
    db: &PgPool,
    actor: Uuid,
    id: Uuid,
    note: &str,
) -> Result<(), ApiError> {
    let note = reason(note)?;
    let mut tx = db.begin().await?;
    if !crate::videos::service::take_down(&mut tx, id).await? {
        return Err(missing());
    }
    audit(&mut tx, actor, "video.take_down", &id.to_string(), note).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn retry(
    db: &PgPool,
    actor: Uuid,
    id: Uuid,
    note: &str,
    retention_days: i32,
) -> Result<(), ApiError> {
    let note = reason(note)?;
    let mut tx = db.begin().await?;
    let payload: Value = sqlx::query_scalar(
        "select payload from jobs where id=$1 and kind='transcode' and failed_at is not null",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(missing)?;
    let video = payload
        .get("video_id")
        .and_then(Value::as_str)
        .and_then(|raw| Uuid::parse_str(raw).ok())
        .ok_or_else(|| conflict("This job has no valid video reference."))?;
    let updated = sqlx::query(
        "update videos set status='processing',error_code=null,updated_at=now()
         where id=$1 and status='failed' and deleted_at is null and source_purged_at is null
           and coalesce(ready_at,updated_at)>=clock_timestamp()-make_interval(days=>$2)",
    )
    .bind(video)
    .bind(retention_days)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(conflict(
            "The failed video or its source is unavailable for retry.",
        ));
    }
    let job = zeno_core::jobs::enqueue(&mut *tx, "transcode", &json!({"video_id":video}))
        .await?
        .ok_or_else(|| conflict("A transcode for this video is already queued."))?;
    audit(&mut tx, actor, "job.retry", &format!("{id}/{job}"), note).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct FlagRequest {
    pub enabled: bool,
    pub reason: String,
}

pub(super) async fn flag(
    db: &PgPool,
    actor: Uuid,
    key: &str,
    body: FlagRequest,
) -> Result<(), ApiError> {
    let note = reason(&body.reason)?;
    let bytes = key.as_bytes();
    if !(2..=64).contains(&bytes.len())
        || !bytes[0].is_ascii_lowercase()
        || !bytes
            .iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
    {
        return Err(ApiError::validation(vec![FieldError::new(
            "key",
            "Use 2 to 64 lowercase letters, digits or underscores, starting with a letter.",
        )]));
    }
    let mut tx = db.begin().await?;
    let changed=sqlx::query(
        "insert into flags(key,enabled,changed_by) values($1,$2,$3)
         on conflict(key) do update set enabled=excluded.enabled,changed_by=excluded.changed_by,updated_at=now()
         where flags.enabled<>excluded.enabled"
    ).bind(key).bind(body.enabled).bind(actor).execute(&mut *tx).await?.rows_affected();
    if changed == 0 {
        return Err(ApiError::Http {
            status: StatusCode::CONFLICT,
            code: "flag_unchanged",
            message: "The flag already has that value.".into(),
        });
    }
    audit(
        &mut tx,
        actor,
        if body.enabled {
            "flag.enable"
        } else {
            "flag.disable"
        },
        key,
        note,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
