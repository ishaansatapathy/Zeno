mod common;

use axum::http::{Method, StatusCode};
use common::media::ready_video;
use common::*;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

fn playback(response: &Res) -> (&str, &str) {
    assert_eq!(response.status, StatusCode::CREATED, "{:?}", response.body);
    let view = &response.body["playback"];
    let session = view["session_id"].as_str().unwrap();
    let token = view["playlist_url"]
        .as_str()
        .unwrap()
        .split_once("?t=")
        .unwrap()
        .1;
    (session, token)
}

async fn send(app: &App, session: &str, token: &str, events: Value) -> Res {
    app.post(&format!("/v1/play/{session}/events"))
        .json(json!({"token": token, "events": events}))
        .send()
        .await
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn shared_playback_events_are_bounded_deduplicated_and_stop_on_revoke(pool: PgPool) {
    let app = app(pool.clone());
    let owner = signup_creator(&app, "events@example.com").await;
    let video = ready_video(&app, &owner, &pool).await;
    let recording = app
        .post("/v1/recordings")
        .jar(&owner)
        .json(json!({"title": "Playback events", "source": "upload", "video_id": video}))
        .send()
        .await;
    let rec = recording.body["recording"]["id"].as_str().unwrap();
    let link = app
        .post(&format!("/v1/recordings/{rec}/links"))
        .jar(&owner)
        .json(json!({}))
        .send()
        .await;
    let code = link.body["link"]["code"].as_str().unwrap();
    let link_id = link.body["link"]["id"].as_str().unwrap();
    let started = app
        .post(&format!("/v1/s/{code}/play"))
        .json(json!({}))
        .send()
        .await;
    let (session, token) = playback(&started);
    let id = Uuid::parse_str(session).unwrap();
    sqlx::query("update playback_sessions set started_at=now()-interval '2 seconds' where id=$1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let seen: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("select last_seen_at from playback_sessions where id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();

    let bad = send(
        &app,
        session,
        token,
        json!([{"seq": 3, "kind": "first_frame", "value": 2, "email": "x@y.test"}]),
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);
    let too_large = app
        .post(&format!("/v1/play/{session}/events"))
        .raw_body(vec![b' '; 8193], Some("application/json"))
        .send()
        .await;
    assert_eq!(too_large.status, StatusCode::PAYLOAD_TOO_LARGE);
    let batch =
        json!([{"seq": 4, "kind": "first_frame", "value": 200}, {"seq": 1, "kind": "play_start"}]);
    let (one, two) = tokio::join!(
        send(&app, session, token, batch.clone()),
        send(&app, session, token, batch),
    );
    for response in [one, two] {
        assert_eq!(
            response.status,
            StatusCode::NO_CONTENT,
            "{:?}",
            response.body
        );
    }
    let after: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("select last_seen_at from playback_sessions where id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(seen, after, "telemetry is not a heartbeat");

    // An explicit stop can race with the last browser beacon. Fix the watch window to 1 second.
    sqlx::query(
        "update playback_sessions set ended_at=started_at+interval '1 second', \
        end_reason='stopped' where id=$1",
    )
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    let watch = json!([{"seq": 5, "kind": "watch_time", "value": 30000}]);
    for _ in 0..2 {
        assert_eq!(
            send(&app, session, token, watch.clone()).await.status,
            StatusCode::NO_CONTENT
        );
    }
    let time: Option<i32> =
        sqlx::query_scalar("select value from playback_events where session_id=$1 and seq=5")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(time, Some(2000), "at most 2x server elapsed time");
    let rows: i64 = sqlx::query_scalar("select count(*) from playback_events where session_id=$1")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 3);

    let revoked = app
        .req(
            Method::DELETE,
            &format!("/v1/recordings/{rec}/links/{link_id}"),
        )
        .jar(&owner)
        .send()
        .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    let rejected = send(&app, session, token, json!([{"seq": 6, "kind": "ended"}])).await;
    assert_eq!(rejected.code(), "playback_denied");
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn partition_maintenance_drops_old_days_and_keeps_the_next_week(pool: PgPool) {
    sqlx::query("select maintain_playback_event_partitions(date '2000-01-01')")
        .execute(&pool)
        .await
        .unwrap();
    zeno_api::playback::events::maintain_partitions(&pool)
        .await
        .unwrap();
    let (old, future): (bool, bool) = sqlx::query_as(
        "select to_regclass('playback_events_20000101') is not null, \
           to_regclass('playback_events_' || to_char((now() at time zone 'UTC')::date+7, 'YYYYMMDD')) is not null",
    ).fetch_one(&pool).await.unwrap();
    assert_eq!((old, future), (false, true));
}
