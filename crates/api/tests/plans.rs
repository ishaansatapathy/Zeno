//! Plans: which one a creator is on and when it stops counting, what each limit refuses and what it never touches,
//! that a smaller plan takes nothing away, and that uploads started together cannot all take the last place.

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use futures_util::future::join_all;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

macro_rules! db_test {
    ($(#[$meta:meta])* async fn $name:ident($pool:ident: PgPool) $body:block) => {
        $(#[$meta])*
        #[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
        async fn $name($pool: PgPool) $body
    };
}

const MIB: u64 = 1024 * 1024;

async fn upload(app: &App, jar: &Jar, size: u64) -> Res {
    app.post("/v1/videos")
        .jar(jar)
        .json(json!({"filename": "Lecture.mp4", "size_bytes": size, "content_type": "video/mp4"}))
        .send()
        .await
}

async fn plan(app: &App, jar: &Jar) -> Value {
    let res = app.get("/v1/me/plan").jar(jar).send().await;
    assert_eq!(res.status, StatusCode::OK, "{:?}", res.body);
    res.body["plan"].clone()
}

async fn user_id(pool: &PgPool, email: &str) -> Uuid {
    sqlx::query_scalar("select id from users where email = $1")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A plan with these limits (replacing any of that name), assignable, and the creator put on it. `ends` is a SQL
/// interval from now, negative for "already over", and empty for no end; for a trial it is when the trial ends.
async fn put_on_plan(
    pool: &PgPool,
    email: &str,
    id: &str,
    limits: Value,
    status: &str,
    ends: &str,
) {
    sqlx::query(
        "insert into plans (id, name, limits, assignable) values ($1, initcap($1), $2, true) \
         on conflict (id) do update set limits = excluded.limits",
    )
    .bind(id)
    .bind(limits)
    .execute(pool)
    .await
    .unwrap();
    let user = user_id(pool, email).await;
    let end = if ends.is_empty() {
        "null".to_owned()
    } else {
        format!("now() + interval '{ends}'")
    };
    let (trial_end, period_end) = if status == "trial" {
        (end, "null".to_owned())
    } else {
        ("null".to_owned(), end)
    };
    let sql = format!(
        "insert into creator_subscriptions (user_id, plan_id, status, trial_ends_at, period_start, period_end) \
         values ($1, $2, '{status}', {trial_end}, now() - interval '30 days', {period_end}) \
         on conflict (user_id) do update set plan_id = excluded.plan_id, status = excluded.status, \
              trial_ends_at = excluded.trial_ends_at, period_end = excluded.period_end"
    );
    sqlx::query(&sql)
        .bind(user)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
}

db_test! {
    async fn a_creator_with_no_subscription_is_on_starter_and_nothing_changed_for_them(pool: PgPool) {
        let app = app_with_tweaked_config(pool, |config| config.default_storage_quota_bytes = 100 * MIB);
        let asha = signup_creator(&app, "asha@plans.in").await;
        let shown = plan(&app, &asha).await;
        assert_eq!(shown["id"], "starter");
        assert_eq!(shown["status"], Value::Null);
        // Starter says nothing, so the service's own numbers apply, as before plans existed.
        assert_eq!(shown["limits"], json!({"storage_bytes": 100 * MIB, "videos": null, "workspace_people": 50, "watch_seconds_monthly": null}));
        assert_eq!(shown["usage"], json!({"storage_bytes": 0, "videos": 0}));
        for _ in 0..5 {
            assert_eq!(upload(&app, &asha, MIB).await.status, StatusCode::CREATED);
        }
        assert_eq!(plan(&app, &asha).await["usage"]["videos"], 5);
        assert_eq!(app.get("/v1/me/plan").send().await.status, StatusCode::UNAUTHORIZED);
    }
}

db_test! {
    async fn a_plans_video_limit_refuses_the_next_one_and_deleting_gives_the_place_back(pool: PgPool) {
        let app = app_with_tweaked_config(pool.clone(), |config| config.default_storage_quota_bytes = 1000 * MIB);
        let asha = signup_creator(&app, "asha@plans.in").await;
        put_on_plan(&pool, "asha@plans.in", "small", json!({"videos": 2}), "active", "30 days").await;

        let first = upload(&app, &asha, MIB).await;
        assert_eq!(first.status, StatusCode::CREATED);
        assert_eq!(upload(&app, &asha, MIB).await.status, StatusCode::CREATED);
        let refused = upload(&app, &asha, MIB).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{:?}", refused.body);
        assert_eq!(refused.code(), "video_limit_reached");
        let message = refused.body["error"]["message"].as_str().unwrap();
        assert!(message.contains("Small") && message.contains("2 videos") && message.contains("you have 2"), "{message}");
        let rows: i64 = sqlx::query_scalar("select count(*) from videos").fetch_one(&pool).await.unwrap();
        assert_eq!(rows, 2, "a refused upload leaves no row");

        let id = first.body["video"]["id"].as_str().unwrap();
        let gone = app.req(Method::DELETE, &format!("/v1/videos/{id}")).jar(&asha).send().await;
        assert_eq!(gone.status, StatusCode::NO_CONTENT);
        assert_eq!(upload(&app, &asha, MIB).await.status, StatusCode::CREATED, "the place came back");

        // Somebody on starter is not held to it.
        let ben = signup_creator(&app, "ben@plans.in").await;
        for _ in 0..3 {
            assert_eq!(upload(&app, &ben, MIB).await.status, StatusCode::CREATED);
        }
        // A recording counts as a video too.
        let recording = app.post("/v1/videos/streaming").jar(&asha)
            .json(json!({"filename": "r.webm", "content_type": "video/webm", "part_size_bytes": 5 * MIB})).send().await;
        assert_eq!(recording.code(), "video_limit_reached", "{:?}", recording.body);
    }
}

db_test! {
    async fn a_plans_storage_limit_applies_but_the_accounts_own_limit_still_wins(pool: PgPool) {
        let app = app_with_tweaked_config(pool.clone(), |config| config.default_storage_quota_bytes = 1000 * MIB);
        let asha = signup_creator(&app, "asha@plans.in").await;
        put_on_plan(&pool, "asha@plans.in", "tight", json!({"storage_bytes": 10 * MIB}), "active", "30 days").await;
        assert_eq!(plan(&app, &asha).await["limits"]["storage_bytes"], 10 * MIB);
        assert_eq!(upload(&app, &asha, 11 * MIB).await.code(), "storage_quota_exceeded");
        assert_eq!(upload(&app, &asha, 10 * MIB).await.status, StatusCode::CREATED);

        // An operator's number on the account beats the plan, in both directions.
        sqlx::query("update users set storage_quota_bytes = $2 where email = $1")
            .bind("asha@plans.in").bind(500 * MIB as i64).execute(&pool).await.unwrap();
        assert_eq!(plan(&app, &asha).await["limits"]["storage_bytes"], 500 * MIB);
        assert_eq!(upload(&app, &asha, 20 * MIB).await.status, StatusCode::CREATED, "more than the plan, less than the account");
    }
}

db_test! {
    async fn a_trial_a_late_payment_a_cancellation_and_a_period_that_ended_each_count_as_they_should(pool: PgPool) {
        let app = app_with_tweaked_config(pool.clone(), |config| config.default_storage_quota_bytes = 1000 * MIB);
        let asha = signup_creator(&app, "asha@plans.in").await;
        let cases: [(&str, &str, &str); 8] = [
            // status, ends from now, the plan that counts
            ("trial", "10 days", "gold"),
            ("trial", "-1 minute", "starter"),
            ("active", "10 days", "gold"),
            // A paid period that has ended is not a lapsed plan: it is a grace period (and then a restriction, see billing.rs).
            ("active", "-1 minute", "gold"),
            ("active", "", "gold"),
            ("past_due", "3 days", "gold"),
            ("past_due", "-3 days", "gold"),
            ("canceled", "10 days", "starter"),
        ];
        for (status, ends, expect) in cases {
            put_on_plan(&pool, "asha@plans.in", "gold", json!({"videos": 7}), status, ends).await;
            let shown = plan(&app, &asha).await;
            assert_eq!(shown["id"], expect, "{status} ending in '{ends}'");
            if expect == "gold" {
                assert_eq!(shown["limits"]["videos"], 7);
                assert_eq!(shown["status"], status);
            } else {
                assert_eq!(shown["limits"]["videos"], Value::Null);
                assert_eq!(shown["status"], Value::Null, "a subscription that does not count is not reported");
            }
        }
        // A trial must say when it ends, and a period must run forward.
        let user = user_id(&pool, "asha@plans.in").await;
        let no_end = sqlx::query("update creator_subscriptions set status = 'trial', trial_ends_at = null where user_id = $1")
            .bind(user).execute(&pool).await;
        assert!(no_end.is_err());
        let backwards = sqlx::query("update creator_subscriptions set period_end = period_start where user_id = $1")
            .bind(user).execute(&pool).await;
        assert!(backwards.is_err());
    }
}

db_test! {
    async fn moving_to_a_smaller_plan_takes_nothing_away(pool: PgPool) {
        let app = app_with_tweaked_config(pool.clone(), |config| config.default_storage_quota_bytes = 1000 * MIB);
        let asha = signup_creator(&app, "asha@plans.in").await;
        let mut ids = Vec::new();
        for _ in 0..4 {
            let made = upload(&app, &asha, 5 * MIB).await;
            assert_eq!(made.status, StatusCode::CREATED);
            ids.push(made.body["video"]["id"].as_str().unwrap().to_owned());
        }
        // Down to one video and 10 MiB: below what is already kept (four videos, 20 MiB).
        put_on_plan(&pool, "asha@plans.in", "tiny", json!({"videos": 1, "storage_bytes": 10 * MIB}), "active", "30 days").await;

        let shown = plan(&app, &asha).await;
        assert_eq!(shown["usage"], json!({"storage_bytes": 20 * MIB, "videos": 4}), "all of it is still counted and kept");
        assert_eq!(app.get("/v1/me/storage").jar(&asha).send().await.body["storage"]["remaining_bytes"], 0, "never below zero");
        for id in &ids {
            let seen = app.get(&format!("/v1/videos/{id}")).jar(&asha).send().await;
            assert_eq!(seen.status, StatusCode::OK, "{id}: {:?}", seen.body);
        }
        // Nothing new until back under: the bytes are told first, since they are the stricter limit here.
        assert_eq!(upload(&app, &asha, MIB).await.code(), "storage_quota_exceeded");
        // Deleting down to the limits brings the right back.
        for id in &ids {
            app.req(Method::DELETE, &format!("/v1/videos/{id}")).jar(&asha).send().await;
        }
        assert_eq!(upload(&app, &asha, MIB).await.status, StatusCode::CREATED);
        assert_eq!(upload(&app, &asha, MIB).await.code(), "video_limit_reached", "room in bytes is not room in places");
    }
}

db_test! {
    async fn uploads_started_together_cannot_all_take_the_last_place(pool: PgPool) {
        let app = app_with_tweaked_config(pool.clone(), |config| config.default_storage_quota_bytes = 1000 * MIB);
        let asha = signup_creator(&app, "asha@plans.in").await;
        put_on_plan(&pool, "asha@plans.in", "three", json!({"videos": 3}), "active", "30 days").await;
        assert_eq!(upload(&app, &asha, MIB).await.status, StatusCode::CREATED);

        let attempts = (0..10).map(|_| upload(&app, &asha, MIB));
        let answers = join_all(attempts).await;
        let made = answers.iter().filter(|r| r.status == StatusCode::CREATED).count();
        let refused = answers.iter().filter(|r| r.status == StatusCode::FORBIDDEN && r.code() == "video_limit_reached").count();
        assert_eq!((made, refused), (2, 8), "room for two more, and every other answer was the limit");
        let rows: i64 = sqlx::query_scalar("select count(*) from videos").fetch_one(&pool).await.unwrap();
        assert_eq!(rows, 3);
    }
}

db_test! {
    async fn a_workspaces_size_follows_the_plan_of_its_first_owner(pool: PgPool) {
        let app = app(pool.clone());
        let asha = signup_creator(&app, "asha@plans.in").await;
        let made = app.post("/v1/workspaces").jar(&asha).json(json!({"name": "Maths 9A"})).send().await;
        assert_eq!(made.status, StatusCode::CREATED, "{:?}", made.body);
        let id = made.body["workspace"]["id"].as_str().unwrap().to_owned();
        put_on_plan(&pool, "asha@plans.in", "pair", json!({"workspace_people": 2}), "active", "30 days").await;
        assert_eq!(plan(&app, &asha).await["limits"]["workspace_people"], 2);

        let invite = |email: &'static str| {
            app.post(&format!("/v1/workspaces/{id}/invites")).jar(&asha).json(json!({"email": email, "role": "member"})).send()
        };
        // Asha herself is one person; one open invitation makes two.
        assert_eq!(invite("ben@plans.in").await.status, StatusCode::CREATED);
        let full = invite("cy@plans.in").await;
        assert_eq!(full.status, StatusCode::CONFLICT, "{:?}", full.body);
        assert_eq!(full.code(), "workspace_full");

        // A bigger plan makes room, and a smaller one never removes anybody who is already in.
        put_on_plan(&pool, "asha@plans.in", "pair", json!({"workspace_people": 3}), "active", "30 days").await;
        assert_eq!(invite("cy@plans.in").await.status, StatusCode::CREATED);
        sqlx::query("update plans set limits = '{\"workspace_people\": 1}' where id = 'pair'").execute(&pool).await.unwrap();
        let still: i64 = sqlx::query_scalar("select count(*) from workspace_members").fetch_one(&pool).await.unwrap();
        assert_eq!(still, 1);
        assert_eq!(invite("di@plans.in").await.code(), "workspace_full");
    }
}

db_test! {
    async fn the_database_refuses_a_plan_that_would_lock_people_out(pool: PgPool) {
        for (limits, ok) in [
            (json!({"videos": 3}), true),
            (json!({"videos": 0, "flags": {"live": true}}), true),
            (json!({"videos": -1}), false),
            (json!({"videos": 1.5}), false),
            (json!({"storage_bytes": "10"}), false),
            (json!({"workspace_people": null}), false),
            (json!([1, 2]), false),
        ] {
            let put = sqlx::query("insert into plans (id, name, limits) values ($1, 'x', $2)")
                .bind(format!("p{}", Uuid::new_v4().simple().to_string().get(..8).unwrap()))
                .bind(&limits)
                .execute(&pool)
                .await;
            assert_eq!(put.is_ok(), ok, "{limits}");
        }
        // The two plans that exist from the start.
        let ids: Vec<String> = sqlx::query_scalar("select id from plans where assignable order by id").fetch_all(&pool).await.unwrap();
        assert_eq!(ids[..2], ["internal", "starter"]);
        let price: Option<i64> = sqlx::query_scalar("select price_paise_monthly from plans where id = 'starter'").fetch_one(&pool).await.unwrap();
        assert_eq!(price, None, "nothing is priced yet");
    }
}
