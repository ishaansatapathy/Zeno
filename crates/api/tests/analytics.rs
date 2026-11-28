mod common;

use axum::http::StatusCode;
use chrono::{Duration, NaiveDate};
use common::{contract::Contract, *};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;
use zeno_api::analytics::refresh::{rebuild, run_once};

async fn ist_today(pool: &PgPool) -> NaiveDate {
    sqlx::query_scalar("select (now() at time zone 'Asia/Kolkata')::date")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn course_rollups_preserve_history_and_recompute_late_ist_data(pool: PgPool) {
    let app = app(pool.clone());
    let creator = signup_creator(&app, "analytics-owner@example.com").await;
    let student = signup_verified(&app, "analytics-student@example.com").await;
    let course = app
        .post("/v1/courses")
        .jar(&creator)
        .json(json!({"title": "Analytics course", "description": "Course", "price_paise": 1200}))
        .send()
        .await;
    assert_eq!(course.status, StatusCode::CREATED, "{:?}", course.body);
    let course = Uuid::parse_str(course.body["course"]["id"].as_str().unwrap()).unwrap();
    let video: Uuid = sqlx::query_scalar(
        "insert into videos(owner_id,title,original_filename,content_type,size_bytes,part_size,source_key,status,duration_seconds)
         select creator_id,'Recorded lesson','lesson.mp4','video/mp4',1,5242880,'uploads/analytics','ready',600
         from courses where id=$1 returning id",
    )
    .bind(course).fetch_one(&pool).await.unwrap();
    let lesson: Uuid = sqlx::query_scalar(
        "insert into lessons(course_id,position,video_id,title,deleted_at,deleted_position)
         values ($1,-1,$2,'Historical lesson',now(),1) returning id",
    )
    .bind(course)
    .bind(video)
    .fetch_one(&pool)
    .await
    .unwrap();
    let today = ist_today(&pool).await;
    let yesterday = today - Duration::days(1);
    let before = yesterday - Duration::days(1);
    sqlx::query(
        "insert into lesson_analytics_samples(observed_at,lesson_id,viewer_key,is_view,watch_seconds,is_completion,coverage)
         select ($2::date::timestamp at time zone 'Asia/Kolkata')+seconds*interval '1 second',
                $1,decode(viewer,'hex'),started,watched,completed,bits::bit(100)
         from (values (-1,'01',true,12,false,'110'), (0,'01',true,6,true,'011'),
                      (1,'02',true,6,false,'100')) f(seconds,viewer,started,watched,completed,bits)",
    )
    .bind(lesson).bind(today).execute(&pool).await.unwrap();

    let buyer: Uuid =
        sqlx::query_scalar("select id from users where email='analytics-student@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    recorded_sale_and_refunds(&pool, course, buyer, today).await;
    assert!(run_once(&pool).await.unwrap());
    let url = format!("/v1/analytics/courses/{course}?from={before}&to={today}");
    let response = app.get(&url).jar(&creator).send().await;
    let contract = Contract::new();
    let path = "/v1/analytics/courses/{id}";
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
    contract.check("get", path, &response);
    let report = response.body;
    assert_eq!(report["timezone"], "Asia/Kolkata");
    assert_eq!(
        report["totals"],
        json!({
            "views":3,"unique_viewers":2,"watch_seconds":24,"completions":1,
            "revenue_paise":1200,"refunded_paise":400,"net_revenue_paise":800,
            "enrollments":1,"refunds":1
        })
    );
    assert_eq!(report["daily"][0]["revenue_paise"], 0);
    assert_eq!(report["daily"][1]["revenue_paise"], 1200);
    assert_eq!(report["daily"][2]["refunded_paise"], 400);
    let lesson_report = &report["lessons"][0];
    assert_eq!(lesson_report["deleted"], true);
    assert_eq!(lesson_report["unique_viewers"], 2);
    let coverage = lesson_report["retention"].as_array().unwrap();
    assert_eq!(coverage.len(), 100);
    assert_eq!(&coverage[..4], [json!(2), json!(1), json!(1), json!(0)]);
    assert_eq!(
        lesson_report["top_dropoffs"][0],
        json!({"bucket":1,"time_seconds":6,"viewers_lost":1})
    );
    let daily: Vec<(NaiveDate, i64, i64)> = sqlx::query_as(
        "select day,views,unique_viewers from lesson_stats_daily where lesson_id=$1 order by day",
    )
    .bind(lesson)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(daily, [(yesterday, 1, 1), (today, 2, 2)]);

    let blocked = app.get(&url).jar(&student).send().await;
    assert_eq!(blocked.status, StatusCode::FORBIDDEN);
    contract.check("get", path, &blocked);
    let bad = app
        .get(&format!("/v1/analytics/courses/{course}?from=2026-1-01"))
        .jar(&creator)
        .send()
        .await;
    assert_eq!(bad.status, StatusCode::UNPROCESSABLE_ENTITY);
    contract.check("get", path, &bad);

    sqlx::query(
        "insert into lesson_analytics_samples(observed_at,lesson_id,viewer_key,watch_seconds,coverage)
         values (($2::date::timestamp at time zone 'Asia/Kolkata')-interval '1 second',$1,decode('01','hex'),6,B'0001'::bit(100))",
    ).bind(lesson).bind(today).execute(&pool).await.unwrap();
    for _ in 0..2 {
        assert!(run_once(&pool).await.unwrap());
        let refreshed = app.get(&url).jar(&creator).send().await;
        assert_eq!(refreshed.status, StatusCode::OK, "{:?}", refreshed.body);
        assert_eq!(refreshed.body["totals"]["watch_seconds"], 30);
        assert_eq!(refreshed.body["totals"]["unique_viewers"], 2);
        assert_eq!(refreshed.body["lessons"][0]["retention"][3], 1);
    }

    let missed_day = today - Duration::days(5);
    sqlx::query("select maintain_lesson_sample_partitions($1)")
        .bind(missed_day)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("update analytics_refresh_state set through_day=$1")
        .bind(missed_day)
        .execute(&pool)
        .await
        .unwrap();
    for expected in [4, 5] {
        sqlx::query(
            "insert into lesson_analytics_samples(observed_at,lesson_id,viewer_key,is_view)
             values ($2::date::timestamp at time zone 'Asia/Kolkata',$1,decode('01','hex'),true)",
        )
        .bind(lesson)
        .bind(missed_day)
        .execute(&pool)
        .await
        .unwrap();
        assert!(run_once(&pool).await.unwrap());
        if expected == 5 {
            // This day is outside a routine refresh after catch-up. Rebuild it explicitly.
            assert!(rebuild(&pool).await.unwrap());
        }
        let report = app
            .get(&format!("/v1/analytics/courses/{course}?from={missed_day}"))
            .jar(&creator)
            .send()
            .await;
        assert_eq!(report.status, StatusCode::OK, "{:?}", report.body);
        assert_eq!(report.body["totals"]["views"], expected);
    }
}

async fn recorded_sale_and_refunds(pool: &PgPool, course: Uuid, buyer: Uuid, today: NaiveDate) {
    sqlx::query(
        "with order_row as (
             insert into orders(user_id,course_id,amount_paise,price_snapshot,status,provider,provider_order_id,expires_at,paid_at)
             values ($1,$2,1200,'{}','paid','fake','analytics-order',now(),
                     ($3::date::timestamp at time zone 'Asia/Kolkata')-interval '1 second')
             returning id,paid_at
         ), charges as (
             insert into payments(provider_ref,amount_paise,status,raw_event,order_id)
             select reference,1200,status,'{}',id from order_row
             cross join (values ('analytics-sale','confirmed'::payment_status),
                                ('analytics-duplicate','refunded'::payment_status)) p(reference,status)
             returning id,order_id,provider_ref
         ), sale_journal as (
             insert into ledger_journals(kind,source_id,order_id)
             select 'sale',id,order_id from charges where provider_ref='analytics-sale'
         ), enrollment as (
             insert into enrollments(user_id,course_id,payment_id,source,created_at)
             select $1,$2,c.id,'payment',o.paid_at from charges c join order_row o on o.id=c.order_id
             where c.provider_ref='analytics-sale'
         )
         insert into refunds(order_id,payment_id,amount_paise,status,origin,completed_at)
         select order_id,id,case when provider_ref='analytics-sale' then 400 else 1200 end,
                'succeeded','provider',$3::date::timestamp at time zone 'Asia/Kolkata'
         from charges",
    ).bind(buyer).bind(course).bind(today).execute(pool).await.unwrap();
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn playback_partition_retains_the_utc_overlap_for_the_oldest_ist_day(pool: PgPool) {
    let today: NaiveDate = sqlx::query_scalar("select (now() at time zone 'UTC')::date")
        .fetch_one(&pool)
        .await
        .unwrap();
    for day in [today - Duration::days(90), today] {
        sqlx::query("select maintain_playback_event_partitions($1)")
            .bind(day)
            .execute(&pool)
            .await
            .unwrap();
    }
    let retained: (bool, bool) = sqlx::query_as(
        "select to_regclass('playback_events_' || to_char($1::date-90,'YYYYMMDD')) is not null,
                to_regclass('playback_events_' || to_char($1::date-91,'YYYYMMDD')) is null",
    )
    .bind(today)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retained, (true, true));
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn playback_quality_suppresses_small_cohorts_and_deduplicates_session_days(pool: PgPool) {
    const PATH: &str = "/v1/admin/analytics/playback";
    let app = app(pool.clone());
    let email = "analytics-admin@example.com";
    signup_verified(&app, email).await;
    sqlx::query("update users set role='admin' where email=$1")
        .bind(email)
        .execute(&pool)
        .await
        .unwrap();
    let admin = Jar::of(&login(&app, email, PASSWORD).await);
    let today = ist_today(&pool).await;
    let yesterday = today - Duration::days(1);
    let url = format!("{PATH}?from={yesterday}&to={today}");
    let contract = Contract::new();
    sqlx::query(
        "insert into playback_events(session_day,session_id,video_id,seq,received_at,kind,value,qoe_viewer_key)
         values ((now() at time zone 'UTC')::date,md5('second-device')::uuid,md5('video')::uuid,
                 0,$1::date::timestamp at time zone 'Asia/Kolkata','watch_time',0,decode('01','hex'))",
    ).bind(today).execute(&pool).await.unwrap();

    for viewers in [4, 5] {
        sqlx::query(
            "insert into playback_events(session_day,session_id,video_id,seq,received_at,kind,value,qoe_viewer_key)
             select (($1::date::timestamp at time zone 'Asia/Kolkata') at time zone 'UTC')::date,
                    md5(n::text)::uuid,md5('video')::uuid,seq,
                    ($1::date::timestamp at time zone 'Asia/Kolkata')+seconds*interval '1 second',
                    kind,case when seq=0 then n*100 else metric end,decode(lpad(to_hex(n),2,'0'),'hex')
             from generate_series(1,$2) n
             cross join (values (0,-1,'first_frame',0),(1,0,'first_frame',9000),
                                (2,0,'rebuffer_end',100),(3,0,'watch_time',400)) e(seq,seconds,kind,metric)
             on conflict do nothing",
        ).bind(today).bind(viewers).execute(&pool).await.unwrap();
        assert!(run_once(&pool).await.unwrap());
        let response = app.get(&url).jar(&admin).send().await;
        assert_eq!(response.status, StatusCode::OK, "{:?}", response.body);
        contract.check("get", PATH, &response);
        assert_eq!(response.body["suppressed"], viewers < 5);
        if viewers < 5 {
            assert!(response.body["metrics"].is_null());
        } else {
            let metrics = &response.body["metrics"];
            assert_eq!(metrics["sessions"], 6);
            assert_eq!(metrics["viewers"], 5);
            assert_eq!(metrics["ttff_p50_ms"], 300.0);
            assert!((metrics["ttff_p95_ms"].as_f64().unwrap() - 480.0).abs() < 1e-8);
            assert_eq!(metrics["rebuffer_ratio"], 0.2);
        }
    }
}
