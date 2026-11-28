mod common;

use axum::http::{Method, StatusCode};
use common::{contract::Contract, media::ready_video, *};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

async fn staff(app: &App, pool: &PgPool, email: &str, role: &str) -> Jar {
    signup_verified(app, email).await;
    sqlx::query("update users set role=$2::user_role where email=$1")
        .bind(email)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    Jar::of(&login(app, email, PASSWORD).await)
}

fn id(value: &Value) -> Uuid {
    Uuid::parse_str(value.as_str().unwrap()).unwrap()
}

async fn act(app: &App, operator: &Jar, target: Uuid, action: &str) -> Res {
    app.post(&format!("/v1/admin/users/{target}/action"))
        .jar(operator)
        .json(json!({"action": action, "reason": "Verified support request"}))
        .send()
        .await
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn restriction_closes_auth_and_playback_and_staff_view_is_read_only(pool: PgPool) {
    let app = app(pool.clone());
    let admin = staff(&app, &pool, "admin@console.test", "admin").await;
    let support_email = "support@console.test";
    let support = staff(&app, &pool, support_email, "support").await;
    let creator_email = "creator@console.test";
    let creator = signup_creator(&app, creator_email).await;
    let video = ready_video(&app, &creator, &pool).await;
    let created = app
        .post("/v1/courses")
        .jar(&creator)
        .json(json!({"title":"Moderated course"}))
        .send()
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let course = &created.body["course"];
    let course_id = id(&course["id"]);
    let creator_id = id(&course["creator_id"]);
    let public = format!("/v1/public/courses/{}", course["slug"].as_str().unwrap());
    let lesson = app
        .post(&format!("/v1/courses/{course_id}/lessons"))
        .jar(&creator)
        .json(json!({"title":"Moderated lesson","video_id":video}))
        .send()
        .await;
    let published = app
        .post(&format!("/v1/courses/{course_id}/publish"))
        .jar(&creator)
        .json(json!({"version":lesson.body["course_version"]}))
        .send()
        .await;
    assert_eq!(published.status, StatusCode::OK, "{:?}", published.body);
    assert_eq!(app.get(&public).send().await.status, StatusCode::OK);
    let started = app
        .post(&format!("/v1/videos/{video}/play"))
        .jar(&creator)
        .send()
        .await;
    assert_eq!(started.status, StatusCode::CREATED, "{:?}", started.body);
    let streaming = id(&started.body["playback"]["session_id"]);

    let directory = app
        .get("/v1/admin/users?q=creator%40console.test")
        .jar(&support)
        .send()
        .await;
    assert_eq!(directory.status, StatusCode::OK, "{:?}", directory.body);
    Contract::new().check("get", "/v1/admin/users", &directory);
    assert_eq!(
        directory.body["users"][0]["masked_email"],
        "c***@console.test"
    );
    assert!(!directory.body.to_string().contains(creator_email));
    assert_eq!(
        act(&app, &support, creator_id, "suspend").await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        act(&app, &admin, creator_id, "suspend").await.status,
        StatusCode::OK
    );
    assert_eq!(
        app.get("/v1/auth/me").jar(&creator).send().await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login(&app, creator_email, PASSWORD).await.code(),
        "account_restricted"
    );
    assert_eq!(app.get(&public).send().await.status, StatusCode::NOT_FOUND);
    let (assigned, rule): (String, String) = sqlx::query_as(
        "select end_reason,playback_access_state(user_id,video_id,null) from playback_sessions where id=$1",
    ).bind(streaming).fetch_one(&pool).await.unwrap();
    assert_eq!(
        (assigned.as_str(), rule.as_str()),
        ("access_revoked", "access_revoked")
    );

    let opened = act(&app, &support, creator_id, "open_view").await;
    assert_eq!(opened.status, StatusCode::OK, "{:?}", opened.body);
    let path = format!("/v1/admin/account-views/{}", id(&opened.body["view"]["id"]));
    let preview = app.get(&path).jar(&support).send().await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.body);
    Contract::new().check("get", "/v1/admin/account-views/{id}", &preview);
    assert_eq!(preview.headers["cache-control"], "private, no-store");
    assert_eq!(preview.body["account"]["user"]["id"], json!(creator_id));
    assert_eq!(preview.body["courses"][0]["title"], "Moderated course");
    assert_eq!(
        app.get("/v1/auth/me").jar(&support).send().await.body["user"]["role"],
        "support"
    );
    let other_login = Jar::of(&login(&app, support_email, PASSWORD).await);
    assert_eq!(
        app.get(&path).jar(&other_login).send().await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.post(&format!("{path}/close"))
            .jar(&support)
            .send()
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.get(&path).jar(&support).send().await.status,
        StatusCode::NOT_FOUND
    );
    let expired = act(&app, &support, creator_id, "open_view").await;
    let expired_id = id(&expired.body["view"]["id"]);
    sqlx::query("update admin_account_views set expires_at=now() where id=$1")
        .bind(expired_id)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        app.get(&format!("/v1/admin/account-views/{expired_id}"))
            .jar(&support)
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    assert_eq!(
        act(&app, &admin, creator_id, "restore").await.status,
        StatusCode::OK
    );
    assert_eq!(app.get(&public).send().await.status, StatusCode::OK);
    assert_eq!(
        app.get("/v1/auth/me").jar(&creator).send().await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login(&app, creator_email, PASSWORD).await.status,
        StatusCode::OK
    );
    let takedown = app
        .post(&format!("/v1/admin/videos/{video}/takedown"))
        .jar(&admin)
        .json(json!({"reason":"Confirmed policy violation"}))
        .send()
        .await;
    assert_eq!(
        takedown.status,
        StatusCode::NO_CONTENT,
        "{:?}",
        takedown.body
    );
    assert_eq!(app.get(&public).send().await.status, StatusCode::NOT_FOUND);
    let failure = sqlx::query("delete from admin_audit")
        .execute(&pool)
        .await
        .unwrap_err();
    assert!(failure.to_string().contains("append-only"));
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn admin_operations_scope_raw_payloads_and_retry_a_failed_video_once(pool: PgPool) {
    let app = app(pool.clone());
    let admin = staff(&app, &pool, "ops@console.test", "admin").await;
    let support = staff(&app, &pool, "observer@console.test", "support").await;
    let creator = signup_creator(&app, "ops-creator@console.test").await;
    let video = ready_video(&app, &creator, &pool).await;
    let created = app
        .post("/v1/courses")
        .jar(&creator)
        .json(json!({"title":"Operations course","price_paise":19900}))
        .send()
        .await;
    let course = id(&created.body["course"]["id"]);
    let owner = id(&created.body["course"]["creator_id"]);
    let order: Uuid = sqlx::query_scalar(
        "insert into orders(user_id,course_id,amount_paise,price_snapshot,provider,expires_at)
         values($1,$2,19900,'{}','fake',now()+interval '1 day') returning id",
    )
    .bind(owner)
    .bind(course)
    .fetch_one(&pool)
    .await
    .unwrap();
    let payment: Uuid = sqlx::query_scalar(
        "insert into payments(order_id,provider_ref,amount_paise,raw_event)
         values($1,'admin-fixture-payment',19900,'{\"customer\":\"provider-only\"}') returning id",
    )
    .bind(order)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "insert into webhook_events(provider,provider_event_id,event_type,payload,order_id,outcome,needs_review)
         values('fake','admin-fixture-event','payment.captured','{}',$1,'amount_mismatch',true)",
    ).bind(order).execute(&pool).await.unwrap();
    sqlx::query("insert into live_sessions(course_id,stream_key_hash,scheduled_at) values($1,'stream-secret-fixture',now())")
        .bind(course).execute(&pool).await.unwrap();
    let job: Uuid = sqlx::query_scalar(
        "update jobs set failed_at=now(),completed_at=null where kind='transcode' and payload->>'video_id'=$1 returning id",
    ).bind(video.to_string()).fetch_one(&pool).await.unwrap();
    sqlx::query("update videos set status='failed',error_code='transcode_failed' where id=$1")
        .bind(video)
        .execute(&pool)
        .await
        .unwrap();

    let order_url = format!("/v1/admin/orders/{order}");
    let detail = app.get(&order_url).jar(&support).send().await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.body["payments"][0]["id"], json!(payment));
    assert!(!detail.body.to_string().contains("provider-only"));
    let body =
        json!({"source":"payment","event_id":payment,"reason":"Verified payment discrepancy"});
    assert_eq!(
        app.post(&format!("{order_url}/payload"))
            .jar(&support)
            .json(body.clone())
            .send()
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    let raw = app
        .post(&format!("{order_url}/payload"))
        .jar(&admin)
        .json(body)
        .send()
        .await;
    assert_eq!(raw.body["payload"]["customer"], "provider-only");
    assert_eq!(raw.headers["cache-control"], "private, no-store");
    assert_eq!(
        app.get("/v1/admin/operations?section=webhooks")
            .jar(&support)
            .send()
            .await
            .body["rows"][0]["status"],
        "Needs review"
    );
    let live = app
        .get("/v1/admin/operations?section=live")
        .jar(&support)
        .send()
        .await;
    assert_eq!(live.body["rows"][0]["status"], "scheduled");
    assert!(!live.body.to_string().contains("stream-secret-fixture"));

    let retry = format!("/v1/admin/jobs/{job}/retry");
    let retry_body = json!({"reason":"Infrastructure available"});
    sqlx::query("update videos set ready_at=now()-interval '365 days' where id=$1")
        .bind(video)
        .execute(&pool)
        .await
        .unwrap();
    let overdue = app
        .post(&retry)
        .jar(&admin)
        .json(retry_body.clone())
        .send()
        .await;
    assert_eq!(overdue.status, StatusCode::CONFLICT);
    sqlx::query("update videos set ready_at=now() where id=$1")
        .bind(video)
        .execute(&pool)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        app.post(&retry).jar(&admin).json(retry_body.clone()).send(),
        app.post(&retry).jar(&admin).json(retry_body).send(),
    );
    assert!(
        [a.status, b.status].contains(&StatusCode::NO_CONTENT),
        "{:?} {:?}",
        a.body,
        b.body
    );
    assert!([a.status, b.status].contains(&StatusCode::CONFLICT));
    let live_jobs: i64 = sqlx::query_scalar(
        "select count(*) from jobs where payload->>'video_id'=$1 and failed_at is null and completed_at is null",
    ).bind(video.to_string()).fetch_one(&pool).await.unwrap();
    assert_eq!(live_jobs, 1);

    let flag = "/v1/admin/flags/course_rollouts";
    let value = json!({"enabled":true,"reason":"Scheduled rollout"});
    assert_eq!(
        app.req(Method::PATCH, flag)
            .jar(&support)
            .json(value.clone())
            .send()
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.req(Method::PATCH, flag)
            .jar(&admin)
            .json(value)
            .send()
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        app.get("/v1/admin/operations?section=flags")
            .jar(&support)
            .send()
            .await
            .body["rows"][0]["status"],
        "Enabled"
    );
    assert_eq!(
        app.get("/v1/admin/operations?section=audit")
            .jar(&support)
            .send()
            .await
            .status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        app.get("/v1/admin/operations?section=audit")
            .jar(&admin)
            .send()
            .await
            .body["rows"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}
