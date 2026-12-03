mod common;

use axum::http::{header, Method, StatusCode};
use common::*;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;
use zeno_api::privacy::{erasure, exports, routes};

fn choices(analytics: bool, marketing: bool) -> serde_json::Value {
    json!({
        "privacy_version": routes::PRIVACY_VERSION, "terms_version": routes::TERMS_VERSION,
        "analytics": analytics, "marketing_email": marketing
    })
}

fn deletion_request(app: &App, jar: &Jar, password: &str) -> Req {
    app.req(Method::DELETE, "/v1/me")
        .jar(jar)
        .json(json!({ "password": password }))
}

async fn deletion_token(app: &App) -> String {
    app.settle().await;
    app.mailer
        .sent()
        .iter()
        .rev()
        .find_map(|mail| {
            mail.text
                .split_once("#confirm-deletion=")
                .map(|(_, raw)| raw.trim().to_owned())
        })
        .expect("account deletion confirmation email")
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn deletion_requires_both_proofs_and_cancels_inside_grace(pool: PgPool) {
    let app = app(pool.clone());
    let owner = signup_verified(&app, "erase-cancel@example.com").await;
    let other = signup_verified(&app, "erase-wrong-account@example.com").await;
    assert_eq!(
        deletion_request(&app, &owner, "wrong").send().await.code(),
        "wrong_password"
    );
    let request = deletion_request(&app, &owner, PASSWORD).send().await;
    assert_eq!(request.status, StatusCode::ACCEPTED, "{:?}", request.body);
    let token = deletion_token(&app).await;
    let confirm = |jar: &Jar| {
        app.post("/v1/me/deletion/confirm")
            .jar(jar)
            .json(json!({"token": token}))
            .send()
    };
    assert_eq!(confirm(&other).await.code(), "invalid_deletion_token");
    let scheduled = confirm(&owner).await;
    assert_eq!(scheduled.status, StatusCode::OK, "{:?}", scheduled.body);
    assert_eq!(confirm(&owner).await.code(), "invalid_deletion_token");
    let remaining: i64 =
        sqlx::query_scalar("select extract(epoch from due_at-now())::bigint from account_erasures")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!((14 * 86400 - 20..=14 * 86400).contains(&remaining));
    assert!(!erasure::erase_due(&app.state).await.unwrap());
    let cancelled = app
        .req(Method::DELETE, "/v1/me/deletion")
        .jar(&owner)
        .send()
        .await;
    assert_eq!(cancelled.status, StatusCode::NO_CONTENT);
    assert_eq!(
        count(&pool, "select count(*) from account_erasures").await,
        0
    );
    assert_eq!(
        app.get("/v1/auth/me").jar(&owner).send().await.status,
        StatusCode::OK
    );
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn due_erasure_rechecks_holds_then_removes_personal_data_and_storage(pool: PgPool) {
    let app = app(pool.clone());
    let owner = signup_creator(&app, "erase-owner@example.com").await;
    let seller = signup_creator(&app, "erase-seller@example.com").await;
    let account: Uuid =
        sqlx::query_scalar("select id from users where email='erase-owner@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let other: Uuid =
        sqlx::query_scalar("select id from users where email='erase-seller@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let video = media::ready_video(&app, &owner, &pool).await;
    let avatar = format!("images/avatars/{account}/fixture.jpg");
    app.state
        .store
        .put_bytes(&avatar, vec![1, 2, 3], "image/jpeg")
        .await
        .unwrap();
    let export_id: Uuid = sqlx::query_scalar(
        "insert into account_exports(user_id,ready_at) values($1,now()) returning id",
    )
    .bind(account)
    .fetch_one(&pool)
    .await
    .unwrap();
    let archive = exports::key(export_id);
    app.state
        .store
        .put_private_json(&archive, b"{}".to_vec())
        .await
        .unwrap();
    let source: String = sqlx::query_scalar("select source_key from videos where id=$1")
        .bind(video)
        .fetch_one(&pool)
        .await
        .unwrap();
    let course: Uuid = sqlx::query_scalar("insert into courses(creator_id,title,slug) values($1,'Fixture course','fixture-course') returning id")
        .bind(other).fetch_one(&pool).await.unwrap();
    let order: Uuid = sqlx::query_scalar(
        "insert into orders(user_id,course_id,amount_paise,price_snapshot,status,provider,expires_at)
         values($1,$2,100,'{}','created','fake',now()+interval '1 hour') returning id",
    ).bind(account).bind(course).fetch_one(&pool).await.unwrap();
    assert_eq!(
        deletion_request(&app, &owner, PASSWORD).send().await.code(),
        "open_orders"
    );
    sqlx::query("update orders set status='paid',paid_at=now(),provider_order_id='settled-erasure-fixture' where id=$1")
        .bind(order).execute(&pool).await.unwrap();
    assert_eq!(
        deletion_request(&app, &owner, PASSWORD).send().await.status,
        StatusCode::ACCEPTED
    );
    let token = deletion_token(&app).await;
    let confirmed = app
        .post("/v1/me/deletion/confirm")
        .jar(&owner)
        .json(json!({"token":token}))
        .send()
        .await;
    assert_eq!(confirmed.status, StatusCode::OK, "{:?}", confirmed.body);
    sqlx::query("update account_erasures set due_at=now()-interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("insert into account_erasure_holds(user_id) values($1)")
        .bind(account)
        .execute(&pool)
        .await
        .unwrap();
    assert!(erasure::erase_due(&app.state).await.unwrap());
    let status = app.get("/v1/me/deletion").jar(&owner).send().await;
    assert_eq!(status.body["blocker"], "erasure_on_hold");
    sqlx::query("delete from account_erasure_holds")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("update account_erasures set retry_at=now()")
        .execute(&pool)
        .await
        .unwrap();
    assert!(erasure::erase_due(&app.state).await.unwrap());
    assert_eq!(
        app.get("/v1/auth/me").jar(&owner).send().await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.get("/v1/auth/me").jar(&seller).send().await.status,
        StatusCode::OK
    );
    assert_eq!(count(&pool, "select count(*) from users where erased_at is not null and email is null and password_hash=''").await, 1);
    assert_eq!(
        count(&pool, "select count(*) from orders where status='paid'").await,
        1
    );
    assert_eq!(count(&pool, "select count(*) from auth_events where email_hash=sha256(convert_to('erase-owner@example.com','UTF8'))").await, 0);
    assert!(sqlx::query("insert into recordings(id,owner_id,source,title) values(gen_random_uuid(),$1,'upload','Stale request')")
        .bind(account).execute(&pool).await.is_err());
    let offline = app_with_tweaked_config(pool.clone(), |config| {
        config.storage.endpoint = "http://127.0.0.1:1".parse().unwrap();
    });
    assert!(erasure::purge_object(&offline.state).await.unwrap());
    assert_eq!(
        count(
            &pool,
            "select count(*) from account_erasure_objects where retry_at>now()"
        )
        .await,
        1
    );
    sqlx::query("update account_erasure_objects set retry_at=now()")
        .execute(&pool)
        .await
        .unwrap();
    for _ in 0..12 {
        if !erasure::purge_object(&app.state).await.unwrap() {
            break;
        }
    }
    assert_eq!(
        count(&pool, "select count(*) from account_erasure_objects").await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "select count(*) from account_erasures where completed_at is not null"
        )
        .await,
        1
    );
    assert!(app.state.store.head(&source).await.unwrap().is_none());
    assert!(app.state.store.head(&avatar).await.unwrap().is_none());
    assert!(app.state.store.head(&archive).await.unwrap().is_none());
    assert!(app
        .state
        .store
        .list_prefix(&format!("videos/{video}/"))
        .await
        .unwrap()
        .is_empty());
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn consent_retries_are_idempotent_and_withdrawal_stops_new_qoe_events(pool: PgPool) {
    let app = app(pool.clone());
    let owner = signup_creator(&app, "privacy-owner@example.com").await;
    let video = media::ready_video(&app, &owner, &pool).await;
    let started = app
        .post(&format!("/v1/videos/{video}/play"))
        .jar(&owner)
        .send()
        .await;
    assert_eq!(started.status, StatusCode::CREATED);
    let session = started.body["playback"]["session_id"].as_str().unwrap();
    let token = started.body["playback"]["playlist_url"]
        .as_str()
        .unwrap()
        .split_once("?t=")
        .unwrap()
        .1;
    let batch = |seq| {
        app.post(&format!("/v1/play/{session}/events"))
            .json(json!({"token": token, "events": [{"seq": seq, "kind": "play_start"}]}))
            .send()
    };
    let save = |analytics, marketing| {
        app.req(Method::PUT, "/v1/me/consents")
            .jar(&owner)
            .json(choices(analytics, marketing))
            .send()
    };
    let outdated = app
        .req(Method::PUT, "/v1/me/consents")
        .jar(&owner)
        .json(json!({
            "privacy_version": "outdated", "terms_version": routes::TERMS_VERSION,
            "analytics": true, "marketing_email": false
        }))
        .send()
        .await;
    assert_eq!(outdated.code(), "notice_changed");
    let (first, retry) = tokio::join!(save(true, false), save(true, false));
    for reply in [first, retry] {
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(reply.body["current"]["analytics"], true);
        assert_eq!(reply.body["current"]["marketing_email"], false);
    }
    assert_eq!(count(&pool, "select count(*) from consents").await, 1);
    assert_eq!(batch(1).await.status, StatusCode::NO_CONTENT);
    assert_eq!(save(false, true).await.body["current"]["analytics"], false);
    assert_eq!(batch(2).await.status, StatusCode::NO_CONTENT);
    assert_eq!(count(&pool, "select count(*) from consents").await, 2);
    let sequences: Vec<i32> =
        sqlx::query_scalar("select seq from playback_events where session_id=$1 order by seq")
            .bind(Uuid::parse_str(session).unwrap())
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(sequences, [1]);
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn export_is_owner_scoped_downloadable_once_ready_and_removed_at_expiry(pool: PgPool) {
    let app = app(pool.clone());
    let owner = signup_verified(&app, "privacy-export@example.com").await;
    let other = signup_verified(&app, "privacy-other@example.com").await;
    app.settle().await;
    let request = || app.post("/v1/me/export").jar(&owner).send();
    let (first, retry) = tokio::join!(request(), request());
    assert_eq!(first.status, StatusCode::ACCEPTED, "{:?}", first.body);
    assert_eq!(retry.body["id"], first.body["id"]);
    let id = Uuid::parse_str(first.body["id"].as_str().unwrap()).unwrap();
    assert_eq!(
        app.get("/v1/me/export/download")
            .jar(&owner)
            .send()
            .await
            .code(),
        "export_not_ready"
    );
    let before = app.mailer.sent().len();
    let offline = app_with_tweaked_config(pool.clone(), |config| {
        config.storage.endpoint = "http://127.0.0.1:1".parse().unwrap();
    });
    assert!(exports::run_once(&offline.state).await.unwrap());
    assert_eq!(
        count(&pool, "select attempts::bigint from account_exports").await,
        1
    );
    assert_eq!(app.mailer.sent().len(), before);
    sqlx::query("update account_exports set next_attempt_at=now() where id=$1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let (one, two) = tokio::join!(exports::run_once(&app.state), exports::run_once(&app.state));
    assert_ne!(one.unwrap(), two.unwrap());
    app.settle().await;
    assert_eq!(app.mailer.sent().len(), before + 1);
    let mail = app.mailer.sent().pop().unwrap();
    assert_eq!(mail.to, "privacy-export@example.com");
    assert!(mail.text.contains("/settings#privacy"));
    assert!(!mail.text.contains("X-Amz-"));

    assert_eq!(
        app.get("/v1/me/export").jar(&other).send().await.body["export"],
        serde_json::Value::Null
    );
    assert_eq!(
        app.get("/v1/me/export/download")
            .jar(&other)
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        app.get("/v1/me/export/download").send().await.status,
        StatusCode::UNAUTHORIZED
    );
    let link = app.get("/v1/me/export/download").jar(&owner).send().await;
    assert_eq!(link.status, StatusCode::OK, "{:?}", link.body);
    assert_eq!(link.headers[header::CACHE_CONTROL], "private, no-store");
    assert_eq!(link.body["expires_in_seconds"], 300);
    let url = link.body["download_url"].as_str().unwrap();
    let mut unsigned = url::Url::parse(url).unwrap();
    unsigned.set_query(None);
    assert!(!reqwest::get(unsigned).await.unwrap().status().is_success());
    let response = reqwest::get(url).await.unwrap().error_for_status().unwrap();
    assert_eq!(
        response.headers()[header::CACHE_CONTROL],
        "private, no-store"
    );
    assert!(response.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .contains("attachment"));
    let archive: serde_json::Value =
        serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
    assert_eq!(archive["account"]["email"], "privacy-export@example.com");
    assert!(!archive["sessions"].as_array().unwrap().is_empty());
    let serialized = archive.to_string();
    for private in [
        "privacy-other@example.com",
        "password_hash",
        "refresh_token_hash",
        "token_hash",
    ] {
        assert!(!serialized.contains(private));
    }

    sqlx::query("update account_exports set requested_at=now()-interval '8 days', expires_at=now()-interval '1 day', next_attempt_at=now() where id=$1")
        .bind(id).execute(&pool).await.unwrap();
    assert_eq!(
        app.get("/v1/me/export/download")
            .jar(&owner)
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
    assert!(exports::purge_expired(&app.state).await.unwrap());
    assert!(app
        .state
        .store
        .head(&exports::key(id))
        .await
        .unwrap()
        .is_none());
    assert_eq!(
        count(&pool, "select count(*) from account_exports").await,
        0
    );
}
