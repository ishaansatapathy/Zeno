//! Usage metering and creator billing: what the daily rollup counts and what it leaves out, that it can be run again
//! without changing the answer, the usage page and its alerts, payments recorded by staff, and the schedule that follows a
//! paid period that has ended (grace, then nothing new can be added, and nothing is ever taken away).

mod common;

use axum::http::StatusCode;
use chrono::{Datelike, Duration, NaiveDate, Utc};
use common::{contract::Contract, *};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;
use zeno_api::usage::rollup::{run_day, RollupError, REBUILDABLE_DAYS};

macro_rules! db_test {
    ($(#[$meta:meta])* async fn $name:ident($pool:ident: PgPool) $body:block) => {
        $(#[$meta])*
        #[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
        async fn $name($pool: PgPool) $body
    };
}

const MIB: u64 = 1024 * 1024;

fn today() -> NaiveDate {
    Utc::now().date_naive()
}

async fn upload(app: &App, jar: &Jar, size: u64) -> Res {
    app.post("/v1/videos")
        .jar(jar)
        .json(json!({"filename": "Lecture.mp4", "size_bytes": size, "content_type": "video/mp4"}))
        .send()
        .await
}

async fn video_id(app: &App, jar: &Jar, size: u64) -> Uuid {
    let made = upload(app, jar, size).await;
    assert_eq!(made.status, StatusCode::CREATED, "{:?}", made.body);
    Uuid::parse_str(made.body["video"]["id"].as_str().unwrap()).unwrap()
}

async fn user_id(pool: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar("select id from users where email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A viewing of `video` that began on `day`, `ms` milliseconds of it watched, as event number `seq` of the session.
async fn watched(pool: &PgPool, video: Uuid, session: Uuid, seq: i32, ms: i32, day: NaiveDate) {
    sqlx::query(
        "insert into playback_events (session_day, session_id, video_id, seq, kind, value) \
         values ($1, $2, $3, $4, 'watch_time', $5)",
    )
    .bind(day)
    .bind(session)
    .bind(video)
    .bind(seq)
    .bind(ms)
    .execute(pool)
    .await
    .unwrap();
}

async fn usage(app: &App, jar: &Jar, query: &str) -> Value {
    let res = app
        .get(&format!("/v1/me/usage{query}"))
        .jar(jar)
        .send()
        .await;
    assert_eq!(res.status, StatusCode::OK, "{:?}", res.body);
    res.body["usage"].clone()
}

async fn rows(pool: &PgPool, owner: Uuid, metric: &str, day: NaiveDate) -> Option<i64> {
    sqlx::query_scalar(
        "select quantity from usage_daily where owner_id = $1 and metric = $2 and day = $3",
    )
    .bind(owner)
    .bind(metric)
    .bind(day)
    .fetch_optional(pool)
    .await
    .unwrap()
}

async fn staff(app: &App, pool: &PgPool, email: &str, role: &str) -> Jar {
    signup_verified(app, email).await;
    sqlx::query("update users set role = $2::user_role where email = $1")
        .bind(email)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    Jar::of(&login(app, email, PASSWORD).await)
}

async fn pay(app: &App, admin: &Jar, creator: Uuid, plan: &str, reference: &str, days: i64) -> Res {
    app.post(&format!("/v1/admin/creators/{creator}/payments"))
        .jar(admin)
        .json(json!({
            "plan_id": plan, "amount_paise": 99_900, "reference": reference,
            "paid_through": Utc::now() + Duration::days(days), "reason": "Bank transfer received",
        }))
        .send()
        .await
}

/// A subscription whose paid period ended `ended_days_ago` days ago (negative: ends that many days from now).
async fn lapse(pool: &PgPool, creator: Uuid, plan: &str, ended_days_ago: i64) {
    sqlx::query(
        "insert into plans (id, name, limits, assignable) values ($1, initcap($1), '{\"videos\": 10}', true) on conflict do nothing",
    )
    .bind(plan)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into creator_subscriptions (user_id, plan_id, status, period_start, period_end) \
         values ($1, $2, 'active', now() - interval '60 days', now() - make_interval(days => $3)) \
         on conflict (user_id) do update set plan_id = excluded.plan_id, status = 'active', \
              period_end = excluded.period_end, period_start = excluded.period_start",
    )
    .bind(creator)
    .bind(plan)
    .bind(ended_days_ago as i32)
    .execute(pool)
    .await
    .unwrap();
}

db_test! {
    async fn the_rollup_counts_each_creators_own_watching_storage_and_encoding(pool: PgPool) {
        let app = app(pool.clone());
        let asha = signup_creator(&app, "asha@usage.in").await;
        let ben = signup_creator(&app, "ben@usage.in").await;
        let first = video_id(&app, &asha, 5 * MIB).await;
        let _second = video_id(&app, &asha, 3 * MIB).await;
        let bens = video_id(&app, &ben, 7 * MIB).await;

        // 30 s and 29.6 s on Asha's video in one viewing, 10 s on Ben's; and an event that is not watching at all.
        let session = Uuid::new_v4();
        watched(&pool, first, session, 0, 30_000, today()).await;
        watched(&pool, first, session, 1, 29_600, today()).await;
        sqlx::query("insert into playback_events (session_day, session_id, video_id, seq, kind, value) values ($1, $2, $3, 2, 'seek', 500)")
            .bind(today()).bind(session).bind(first).execute(&pool).await.unwrap();
        watched(&pool, bens, Uuid::new_v4(), 0, 10_000, today()).await;
        // Two encoding jobs for a 100 s video: they make different renditions, so each counts.
        sqlx::query("update videos set duration_seconds = 100 where id = $1").bind(first).execute(&pool).await.unwrap();
        for kind in ["transcode", "transcode_rest"] {
            sqlx::query("insert into jobs (kind, payload, completed_at) values ($1, $2, now())")
                .bind(kind).bind(json!({"video_id": first})).execute(&pool).await.unwrap();
        }

        run_day(&pool, today()).await.unwrap();
        let mine = usage(&app, &asha, "").await;
        assert_eq!(mine["watch"]["total_seconds"], 60, "59.6 s rounds to the nearest second, and a seek is not watching");
        assert_eq!(mine["storage_bytes_latest"], 8 * MIB);
        assert_eq!(mine["videos_latest"], 2);
        assert_eq!(mine["transcode_media_seconds"], 200);
        assert_eq!(mine["daily"].as_array().unwrap().len(), 1);
        let bens_usage = usage(&app, &ben, "").await;
        assert_eq!(bens_usage["watch"]["total_seconds"], 10);
        assert_eq!(bens_usage["storage_bytes_latest"], 7 * MIB);
        assert_eq!(bens_usage["transcode_media_seconds"], 0);
        assert!(mine["as_of"].is_string());
    }
}

db_test! {
    async fn running_it_again_changes_nothing_and_a_correction_replaces_the_old_number(pool: PgPool) {
        let app = app(pool.clone());
        let asha = signup_creator(&app, "asha@usage.in").await;
        let video = video_id(&app, &asha, MIB).await;
        let owner = user_id(&pool, "asha@usage.in").await;
        watched(&pool, video, Uuid::new_v4(), 0, 20_000, today()).await;

        run_day(&pool, today()).await.unwrap();
        let once = rows(&pool, owner, "watch_seconds", today()).await;
        run_day(&pool, today()).await.unwrap();
        run_day(&pool, today()).await.unwrap();
        assert_eq!(rows(&pool, owner, "watch_seconds", today()).await, once);
        assert_eq!(once, Some(20));
        let count: i64 = sqlx::query_scalar("select count(*) from usage_daily").fetch_one(&pool).await.unwrap();
        assert_eq!(count, 3, "watching, storage and videos: one row each, however often it ran");

        // More is watched: the day is rebuilt, not added to.
        watched(&pool, video, Uuid::new_v4(), 0, 15_000, today()).await;
        run_day(&pool, today()).await.unwrap();
        assert_eq!(rows(&pool, owner, "watch_seconds", today()).await, Some(35));
        // The events are corrected away: the number goes too, instead of lingering.
        sqlx::query("delete from playback_events").execute(&pool).await.unwrap();
        run_day(&pool, today()).await.unwrap();
        assert_eq!(rows(&pool, owner, "watch_seconds", today()).await, None);
        // Another day is untouched by rebuilding this one.
        let yesterday = today() - Duration::days(1);
        sqlx::query("insert into usage_daily (owner_id, day, metric, quantity) values ($1, $2, 'watch_seconds', 99)")
            .bind(owner).bind(yesterday).execute(&pool).await.unwrap();
        run_day(&pool, today()).await.unwrap();
        assert_eq!(rows(&pool, owner, "watch_seconds", yesterday).await, Some(99));
    }
}

db_test! {
    async fn a_day_whose_raw_events_are_gone_or_not_here_yet_is_refused_and_left_alone(pool: PgPool) {
        let app = app(pool.clone());
        let asha = signup_creator(&app, "asha@usage.in").await;
        let owner = user_id(&pool, "asha@usage.in").await;
        let _ = asha;
        let old = today() - Duration::days(REBUILDABLE_DAYS + 1);
        sqlx::query("insert into usage_daily (owner_id, day, metric, quantity) values ($1, $2, 'watch_seconds', 77)")
            .bind(owner).bind(old).execute(&pool).await.unwrap();
        assert!(matches!(run_day(&pool, old).await, Err(RollupError::TooOld(_))));
        assert_eq!(rows(&pool, owner, "watch_seconds", old).await, Some(77), "a real number is not replaced by zero");
        assert!(matches!(run_day(&pool, today() + Duration::days(1)).await, Err(RollupError::Future(_))));
        // The oldest day that can still be rebuilt can be.
        run_day(&pool, today() - Duration::days(REBUILDABLE_DAYS)).await.unwrap();
    }
}

db_test! {
    async fn storage_is_what_was_kept_at_the_end_of_that_day(pool: PgPool) {
        let app = app(pool.clone());
        let asha = signup_creator(&app, "asha@usage.in").await;
        let owner = user_id(&pool, "asha@usage.in").await;
        let yesterday = today() - Duration::days(1);
        let kept = video_id(&app, &asha, 4 * MIB).await;
        let deleted_later = video_id(&app, &asha, 2 * MIB).await;
        let made_today = video_id(&app, &asha, MIB).await;
        let failed = video_id(&app, &asha, 8 * MIB).await;
        // Two began yesterday; one of them is deleted today; one failed; the last only began today.
        sqlx::query("update videos set created_at = now() - interval '1 day' where id = any($1)")
            .bind(vec![kept, deleted_later, failed]).execute(&pool).await.unwrap();
        sqlx::query("update videos set deleted_at = now() where id = $1").bind(deleted_later).execute(&pool).await.unwrap();
        sqlx::query("update videos set status = 'failed' where id = $1").bind(failed).execute(&pool).await.unwrap();
        let _ = made_today;

        run_day(&pool, yesterday).await.unwrap();
        run_day(&pool, today()).await.unwrap();
        // At the end of yesterday: the first two, the one deleted today still there, the failed one not counted.
        assert_eq!(rows(&pool, owner, "storage_bytes", yesterday).await, Some(6 * MIB as i64));
        assert_eq!(rows(&pool, owner, "videos", yesterday).await, Some(2));
        // Now: the kept one and today's.
        assert_eq!(rows(&pool, owner, "storage_bytes", today()).await, Some(5 * MIB as i64));
        assert_eq!(rows(&pool, owner, "videos", today()).await, Some(2));
        let page = usage(&app, &asha, "").await;
        // Yesterday belongs to this month's page unless today is the first.
        let same_month = yesterday.month() == today().month();
        assert_eq!(page["storage_bytes_peak"], if same_month { 6 * MIB } else { 5 * MIB });
        assert_eq!(page["storage_bytes_latest"], 5 * MIB);
    }
}

db_test! {
    async fn the_usage_page_projects_the_month_and_warns_from_eighty_percent(pool: PgPool) {
        let app = app_with_tweaked_config(pool.clone(), |config| config.default_storage_quota_bytes = 10 * MIB);
        let asha = signup_creator(&app, "asha@usage.in").await;
        let owner = user_id(&pool, "asha@usage.in").await;
        let video = video_id(&app, &asha, 7 * MIB).await;
        let fresh = usage(&app, &asha, "").await;
        assert_eq!(fresh["alerts"], json!([]), "70% is not yet eighty");

        // 80% of the storage, and a plan that includes 1000 viewer-seconds a month that has been used up.
        sqlx::query("update videos set size_bytes = $2 where id = $1").bind(video).bind(8 * MIB as i64).execute(&pool).await.unwrap();
        sqlx::query("insert into plans (id, name, limits, assignable) values ('capped', 'Capped', '{\"watch_seconds_monthly\": 1000, \"videos\": 1}', true)")
            .execute(&pool).await.unwrap();
        sqlx::query("insert into creator_subscriptions (user_id, plan_id, status, period_start) values ($1, 'capped', 'active', now() - interval '1 day')")
            .bind(owner).execute(&pool).await.unwrap();
        watched(&pool, video, Uuid::new_v4(), 0, 40_000, today()).await;
        for seq in 1..=25 {
            watched(&pool, video, Uuid::new_v4(), seq, 40_000, today()).await;
        }
        run_day(&pool, today()).await.unwrap();

        let page = usage(&app, &asha, "").await;
        assert_eq!(page["watch"]["total_seconds"], 1040);
        // What those seconds could weigh: 1040 s at 248 kbps and at 2928 kbps, as two bounds and nothing finer.
        assert_eq!(page["watch"]["delivery_estimate"]["at_lowest_quality_bytes"], 1040 * 248 * 125);
        assert_eq!(page["watch"]["delivery_estimate"]["at_highest_quality_bytes"], 1040 * 2928 * 125);
        let alerts = page["alerts"].as_array().unwrap();
        let find = |metric: &str| alerts.iter().find(|a| a["metric"] == metric).unwrap_or_else(|| panic!("no {metric} alert in {alerts:?}"));
        assert_eq!((find("storage_bytes")["level"].as_str(), find("storage_bytes")["percent"].as_i64()), (Some("warning"), Some(80)));
        assert_eq!((find("videos")["level"].as_str(), find("videos")["percent"].as_i64()), (Some("limit"), Some(100)));
        assert_eq!((find("watch_seconds")["level"].as_str(), find("watch_seconds")["percent"].as_i64()), (Some("limit"), Some(104)));

        // Where the month is heading: only once three days have begun, and only for this month.
        let t = today();
        let length = (NaiveDate::from_ymd_opt(t.year() + i32::from(t.month() == 12), if t.month() == 12 { 1 } else { t.month() + 1 }, 1).unwrap()
            - NaiveDate::from_ymd_opt(t.year(), t.month(), 1).unwrap()).num_days();
        let expected = (t.day() >= 3).then(|| 1040 * length / i64::from(t.day()));
        assert_eq!(page["watch"]["projected_seconds"].as_i64(), expected);
        assert_eq!(usage(&app, &asha, "?month=2020-01").await["watch"]["projected_seconds"], Value::Null);
        assert_eq!(usage(&app, &asha, "?month=2020-01").await["watch"]["total_seconds"], 0);
    }
}

db_test! {
    async fn the_usage_page_answers_to_a_month_and_nothing_else(pool: PgPool) {
        let app = app(pool.clone());
        let asha = signup_creator(&app, "asha@usage.in").await;
        for bad in ["?month=2026-13", "?month=26-12", "?month=2026-12-01", "?month=", "?month=2026-12&month=2026-11", "?from=2026-12", "?month=2026-12&extra=1"] {
            let res = app.get(&format!("/v1/me/usage{bad}")).jar(&asha).send().await;
            assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}: {:?}", res.body);
        }
        assert_eq!(app.get("/v1/me/usage").send().await.status, StatusCode::UNAUTHORIZED);
        let contract = Contract::new();
        contract.check("get", "/v1/me/usage", &app.get("/v1/me/usage").jar(&asha).send().await);
        contract.check("get", "/v1/me/usage", &app.get("/v1/me/usage?month=2026-13").jar(&asha).send().await);
        contract.check("get", "/v1/me/usage", &app.get("/v1/me/usage").send().await);
    }
}

db_test! {
    async fn staff_record_a_payment_and_it_makes_the_creator_active_until_the_date_it_covers(pool: PgPool) {
        let app = app(pool.clone());
        let admin = staff(&app, &pool, "admin@usage.in", "admin").await;
        let support = staff(&app, &pool, "support@usage.in", "support").await;
        let asha = signup_creator(&app, "asha@usage.in").await;
        let owner = user_id(&pool, "asha@usage.in").await;
        let contract = Contract::new();
        let path = "/v1/admin/creators/{id}/payments";

        let paid = pay(&app, &admin, owner, "internal", "UTR-1001", 30).await;
        assert_eq!(paid.status, StatusCode::NO_CONTENT, "{:?}", paid.body);
        contract.check("post", path, &paid);
        let shown = app.get("/v1/me/plan").jar(&asha).send().await.body["plan"].clone();
        assert_eq!((shown["id"].as_str(), shown["status"].as_str(), shown["stage"].as_str()), (Some("internal"), Some("active"), Some("current")));
        let audit: i64 = sqlx::query_scalar("select count(*) from admin_audit where action = 'billing.payment_recorded' and target like $1")
            .bind(format!("{owner}/UTR-1001")).fetch_one(&pool).await.unwrap();
        assert_eq!(audit, 1);

        // The same reference again is the same payment: refused, and nothing doubles.
        let again = pay(&app, &admin, owner, "internal", "UTR-1001", 60).await;
        assert_eq!((again.status, again.code()), (StatusCode::CONFLICT, "payment_already_recorded"));
        contract.check("post", path, &again);
        let payments: i64 = sqlx::query_scalar("select count(*) from creator_payments").fetch_one(&pool).await.unwrap();
        assert_eq!(payments, 1);
        // Another reference moves the end on; a period that was still running keeps its start.
        let started: chrono::DateTime<Utc> = sqlx::query_scalar("select period_start from creator_subscriptions where user_id = $1").bind(owner).fetch_one(&pool).await.unwrap();
        assert_eq!(pay(&app, &admin, owner, "internal", "UTR-1002", 60).await.status, StatusCode::NO_CONTENT);
        let (moved, start_now): (chrono::DateTime<Utc>, chrono::DateTime<Utc>) = sqlx::query_as("select period_end, period_start from creator_subscriptions where user_id = $1").bind(owner).fetch_one(&pool).await.unwrap();
        assert!(moved > Utc::now() + Duration::days(59));
        assert_eq!(start_now, started);

        // What is refused: a plan that is not there or not assignable, a period that is over or absurd, a bad reference, a
        // stranger, and anyone who is not an admin.
        sqlx::query("insert into plans (id, name, assignable) values ('draft', 'Draft', false)").execute(&pool).await.unwrap();
        for (plan, reference, days, why) in [("nope", "R1", 30, "no such plan"), ("draft", "R2", 30, "not assignable"), ("internal", "R3", -1, "ended"), ("internal", "R4", 401, "too far"), ("internal", " R5", 30, "padded"), ("internal", "", 30, "empty")] {
            let res = pay(&app, &admin, owner, plan, reference, days).await;
            assert_eq!(res.status, StatusCode::UNPROCESSABLE_ENTITY, "{why}: {:?}", res.body);
        }
        assert_eq!(pay(&app, &admin, Uuid::new_v4(), "internal", "R6", 30).await.status, StatusCode::NOT_FOUND);
        assert_eq!(pay(&app, &support, owner, "internal", "R7", 30).await.status, StatusCode::FORBIDDEN);
        assert_eq!(pay(&app, &asha, owner, "internal", "R8", 30).await.status, StatusCode::FORBIDDEN);
        let anonymous = app.post(&format!("/v1/admin/creators/{owner}/payments")).json(json!({})).send().await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
        let payments: i64 = sqlx::query_scalar("select count(*) from creator_payments").fetch_one(&pool).await.unwrap();
        assert_eq!(payments, 2, "every refusal left nothing behind");
    }
}

db_test! {
    async fn a_period_that_has_ended_is_a_grace_and_then_nothing_new_can_be_added_but_nothing_is_taken_away(pool: PgPool) {
        let app = app_with_tweaked_config(pool.clone(), |config| config.default_storage_quota_bytes = 1000 * MIB);
        let admin = staff(&app, &pool, "admin@usage.in", "admin").await;
        let asha = signup_creator(&app, "asha@usage.in").await;
        let owner = user_id(&pool, "asha@usage.in").await;
        let kept = video_id(&app, &asha, MIB).await;
        let workspace = app.post("/v1/workspaces").jar(&asha).json(json!({"name": "Maths 9A"})).send().await.body["workspace"]["id"].as_str().unwrap().to_owned();

        // Ended yesterday: a grace period, and everything still works.
        lapse(&pool, owner, "pro", 1).await;
        let shown = app.get("/v1/me/plan").jar(&asha).send().await.body["plan"].clone();
        assert_eq!(shown["stage"], "grace");
        assert_eq!(shown["limits"]["videos"], 10);
        // The page can say when it stops being free of consequence, without knowing how long the grace is.
        let parse = |v: &Value| chrono::DateTime::parse_from_rfc3339(v.as_str().unwrap()).unwrap();
        assert_eq!(parse(&shown["restricts_at"]) - parse(&shown["ends_at"]), Duration::days(7));
        assert_eq!(upload(&app, &asha, MIB).await.status, StatusCode::CREATED);

        // Ended 8 days ago, past the 7 of grace: nothing new, in any of the three places a limit applies.
        lapse(&pool, owner, "pro", 8).await;
        let shown = app.get("/v1/me/plan").jar(&asha).send().await.body["plan"].clone();
        assert_eq!(shown["stage"], "restricted");
        assert_eq!(shown["limits"]["videos"], 0);
        assert_eq!(shown["limits"]["storage_bytes"], 0);
        assert_eq!(upload(&app, &asha, MIB).await.code(), "storage_quota_exceeded");
        let recording = app.post("/v1/videos/streaming").jar(&asha).json(json!({"filename": "r.webm", "content_type": "video/webm", "part_size_bytes": 5 * MIB})).send().await;
        assert_ne!(recording.status, StatusCode::CREATED, "{:?}", recording.body);
        let invite = app.post(&format!("/v1/workspaces/{workspace}/invites")).jar(&asha).json(json!({"email": "ben@usage.in", "role": "member"})).send().await;
        assert_eq!((invite.status, invite.code()), (StatusCode::CONFLICT, "workspace_full"));
        // And everything they had is where they left it.
        let seen = app.get(&format!("/v1/videos/{kept}")).jar(&asha).send().await;
        assert_eq!(seen.status, StatusCode::OK, "{:?}", seen.body);
        assert_eq!(app.get(&format!("/v1/workspaces/{workspace}")).jar(&asha).send().await.status, StatusCode::OK);
        let alerts = usage(&app, &asha, "").await["alerts"].clone();
        assert!(alerts.as_array().unwrap().iter().any(|a| a["metric"] == "storage_bytes" && a["level"] == "limit"), "{alerts}");

        // The payment is recorded: everything is open again at once.
        assert_eq!(pay(&app, &admin, owner, "pro", "UTR-2001", 30).await.status, StatusCode::NO_CONTENT);
        let shown = app.get("/v1/me/plan").jar(&asha).send().await.body["plan"].clone();
        assert_eq!((shown["stage"].as_str(), shown["limits"]["videos"].as_i64()), (Some("current"), Some(10)));
        assert_eq!(upload(&app, &asha, MIB).await.status, StatusCode::CREATED);
        // Cancelling is the way out of paying: back to the free plan, not restricted.
        lapse(&pool, owner, "pro", 30).await;
        sqlx::query("update creator_subscriptions set status = 'canceled' where user_id = $1").bind(owner).execute(&pool).await.unwrap();
        let shown = app.get("/v1/me/plan").jar(&asha).send().await.body["plan"].clone();
        assert_eq!((shown["id"].as_str(), shown["stage"].clone()), (Some("starter"), Value::Null));
        assert_eq!(shown["restricts_at"], Value::Null);
    }
}

db_test! {
    async fn each_stage_is_told_to_the_creator_once_and_a_payment_starts_the_next_lapse_afresh(pool: PgPool) {
        let app = app(pool.clone());
        let admin = staff(&app, &pool, "admin@usage.in", "admin").await;
        let _asha = signup_creator(&app, "asha@usage.in").await;
        let _ben = signup_creator(&app, "ben@usage.in").await;
        let owner = user_id(&pool, "asha@usage.in").await;
        let bens = user_id(&pool, "ben@usage.in").await;
        let sent_to = |email: &'static str, topic: &'static str| {
            let app = &app;
            async move {
                app.settle().await;
                app.mailer.sent().into_iter().filter(|m| m.to == email && m.subject.contains(topic)).count()
            }
        };
        let run = || zeno_api::billing::dunning::run_once(&app.state);

        // Nobody is late: nothing is sent. Ben's period has not ended; a pilot with no end never does.
        lapse(&pool, bens, "pro", -5).await;
        assert_eq!(run().await.unwrap(), 0);
        sqlx::query("insert into creator_subscriptions (user_id, plan_id, status) values ($1, 'internal', 'active') on conflict (user_id) do update set period_end = null")
            .bind(owner).execute(&pool).await.unwrap();
        assert_eq!(run().await.unwrap(), 0);

        // Asha's ended 2 days ago: one reminder, however often the job runs, and the stored status shows it.
        lapse(&pool, owner, "pro", 2).await;
        assert_eq!(run().await.unwrap(), 1);
        assert_eq!(run().await.unwrap(), 0);
        assert_eq!(run().await.unwrap(), 0);
        assert_eq!(sent_to("asha@usage.in", "needs a payment").await, 1);
        assert_eq!(sent_to("ben@usage.in", "payment").await, 0);
        let status: String = sqlx::query_scalar("select status::text from creator_subscriptions where user_id = $1").bind(owner).fetch_one(&pool).await.unwrap();
        assert_eq!(status, "past_due");
        let mail = app.mailer.sent().into_iter().find(|m| m.to == "asha@usage.in" && m.subject.contains("needs a payment")).unwrap();
        assert!(mail.text.contains("7 days") && mail.text.contains("students can keep watching"), "{}", mail.text);

        // A week more with no payment: the second notice, once, and it says nothing was removed.
        lapse(&pool, owner, "pro", 9).await;
        sqlx::query("update creator_subscriptions set status = 'past_due' where user_id = $1").bind(owner).execute(&pool).await.unwrap();
        assert_eq!(run().await.unwrap(), 1);
        assert_eq!(run().await.unwrap(), 0);
        assert_eq!(sent_to("asha@usage.in", "paused").await, 1);
        assert_eq!(sent_to("asha@usage.in", "needs a payment").await, 1, "the first notice was not sent again");

        // Paid, then late again a month on: a new occasion, so a new reminder.
        assert_eq!(pay(&app, &admin, owner, "pro", "UTR-3001", 30).await.status, StatusCode::NO_CONTENT);
        assert_eq!(run().await.unwrap(), 0);
        lapse(&pool, owner, "pro", 1).await;
        assert_eq!(run().await.unwrap(), 1);
        assert_eq!(sent_to("asha@usage.in", "needs a payment").await, 2);
        // A creator whose account has been erased is not written to.
        sqlx::query(
            "update users set erased_at = now(), email = null, phone = null, email_verified_at = null, \
             name = 'Deleted account', password_hash = '', suspended_at = now(), suspension_kind = 'banned' where id = $1",
        ).bind(owner).execute(&pool).await.unwrap();
        lapse(&pool, owner, "pro", 20).await;
        assert_eq!(run().await.unwrap(), 0);
    }
}

db_test! {
    async fn a_configured_support_address_is_the_one_a_creator_is_told_to_write_to(pool: PgPool) {
        let app = app_with_tweaked_config(pool.clone(), |config| config.support_email = Some("billing@zeno.test".into()));
        let _asha = signup_creator(&app, "asha@usage.in").await;
        let owner = user_id(&pool, "asha@usage.in").await;
        lapse(&pool, owner, "pro", 2).await;
        assert_eq!(zeno_api::billing::dunning::run_once(&app.state).await.unwrap(), 1);
        lapse(&pool, owner, "pro", 9).await;
        assert_eq!(zeno_api::billing::dunning::run_once(&app.state).await.unwrap(), 1);
        app.settle().await;
        let mails: Vec<_> = app.mailer.sent().into_iter().filter(|m| m.to == "asha@usage.in" && !m.subject.to_lowercase().contains("verify")).collect();
        assert_eq!(mails.len(), 2, "{mails:?}");
        for mail in mails {
            assert!(mail.text.contains("write to billing@zeno.test."), "{}", mail.text);
            assert!(!mail.text.contains("reply to this message"), "{}", mail.text);
        }
    }
}
