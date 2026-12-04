//! What the API reports about itself, and what it must never put in a label.

mod common;

use axum::http::StatusCode;
use common::*;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;
use zeno_api::observability::sample_once;

fn recorded() -> String {
    zeno_core::metrics::render().expect("the recorder is installed")
}

/// The value of the one series whose line contains every fragment, or `None`.
fn series(page: &str, fragments: &[&str]) -> Option<f64> {
    page.lines()
        .find(|line| {
            !line.starts_with('#') && fragments.iter().all(|fragment| line.contains(fragment))
        })
        .and_then(|line| line.rsplit(' ').next())
        .and_then(|value| value.parse().ok())
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn requests_are_counted_by_route_template_and_never_by_what_the_caller_chose(pool: PgPool) {
    zeno_core::metrics::install("api");
    let app = app(pool);
    let workspace = Uuid::new_v4();
    let stray = format!("/no/such/place/{}", Uuid::new_v4());

    assert_eq!(app.get("/health").send().await.status, StatusCode::OK);
    assert_eq!(
        app.get(&format!("/v1/workspaces/{workspace}"))
            .send()
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        app.get(&format!("/v1/workspaces/{}", Uuid::new_v4()))
            .send()
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(app.get(&stray).send().await.status, StatusCode::NOT_FOUND);

    let page = recorded();
    assert_eq!(
        series(
            &page,
            &[
                "http_requests_total{",
                "method=\"GET\"",
                "route=\"/v1/workspaces/:id\"",
                "status=\"401\""
            ]
        ),
        Some(2.0),
        "two different workspace ids are one series: {page}"
    );
    assert!(series(
        &page,
        &[
            "http_requests_total{",
            "route=\"/health\"",
            "status=\"200\""
        ]
    )
    .is_some_and(|n| n >= 1.0));
    assert!(
        series(
            &page,
            &[
                "http_requests_total{",
                "route=\"unmatched\"",
                "status=\"404\""
            ]
        )
        .is_some_and(|n| n >= 1.0),
        "a path that names nothing is one word"
    );
    assert!(
        page.contains("http_request_duration_seconds_bucket{")
            && page.contains("route=\"/v1/workspaces/:id\"")
    );
    assert!(
        page.contains("http_requests_in_flight"),
        "the gauge is there and not left raised"
    );

    // The cardinality guard: nothing the caller chose is anywhere in the output.
    for chosen in [
        workspace.to_string(),
        stray.clone(),
        "no/such/place".to_owned(),
    ] {
        assert!(!page.contains(&chosen), "{chosen} leaked into the metrics");
    }
    let uuid_shaped = page
        .split(|c: char| !(c.is_ascii_hexdigit() || c == '-'))
        .any(|word| word.len() == 36 && word.matches('-').count() == 4);
    assert!(!uuid_shaped, "an id of some kind is in a label");
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn the_sample_reports_queues_and_how_long_things_have_waited_and_clears_a_queue_that_drained(
    pool: PgPool,
) {
    zeno_core::metrics::install("api");
    sqlx::query(
        "insert into jobs (kind, run_at) values ('transcode', now() - interval '90 seconds')",
    )
    .execute(&pool)
    .await
    .unwrap();
    // Not due yet, finished and failed jobs are not a queue that is waiting.
    sqlx::query("insert into jobs (kind, run_at) values ('transcode', now() + interval '1 hour')")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("insert into jobs (kind, run_at, completed_at) values ('transcode', now(), now())")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("insert into jobs (kind, run_at, failed_at) values ('thumbnail', now(), now())")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("insert into email_outbox (to_address, subject, body, expires_at, created_at) values ('a@example.com', 's', 'b', now() + interval '1 day', now() - interval '45 seconds')")
        .execute(&pool)
        .await
        .unwrap();

    sample_once(&pool).await.unwrap();
    let page = recorded();
    assert_eq!(
        series(&page, &["jobs_pending{", "kind=\"transcode\""]),
        Some(2.0),
        "both unfinished jobs wait, the due one and the later one: {page}"
    );
    let oldest = series(
        &page,
        &["jobs_oldest_pending_seconds{", "kind=\"transcode\""],
    )
    .unwrap();
    assert!(
        (90.0..110.0).contains(&oldest),
        "the oldest due job has waited about 90 s, not {oldest}"
    );
    assert_eq!(series(&page, &["jobs_failed_last_hour"]), Some(1.0));
    assert_eq!(series(&page, &["email_outbox_pending"]), Some(1.0));
    assert!(series(&page, &["email_outbox_oldest_seconds"])
        .is_some_and(|age| (45.0..65.0).contains(&age)));
    assert!(series(&page, &["db_pool_max_connections"]).is_some_and(|n| n >= 1.0));
    assert!(series(&page, &["db_pool_connections{", "state=\"in_use\""]).is_some());
    assert_eq!(series(&page, &["account_erasures_overdue"]), Some(0.0));

    // The queue drains: the gauge goes back to zero instead of keeping its last value.
    sqlx::query(
        "update jobs set completed_at = now() where completed_at is null and failed_at is null",
    )
    .execute(&pool)
    .await
    .unwrap();
    sample_once(&pool).await.unwrap();
    let after = recorded();
    assert_eq!(
        series(&after, &["jobs_pending{", "kind=\"transcode\""]),
        Some(0.0)
    );
    assert_eq!(
        series(
            &after,
            &["jobs_oldest_pending_seconds{", "kind=\"transcode\""]
        ),
        Some(0.0)
    );
}

#[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
async fn a_refusal_and_a_forged_webhook_are_counted_by_a_fixed_word(pool: PgPool) {
    zeno_core::metrics::install("api");
    let app = app(pool);

    let forged = app
        .post("/v1/webhooks/razorpay")
        .no_origin()
        .json(json!({"event": "payment.captured"}))
        .send()
        .await;
    assert_eq!(forged.status, StatusCode::UNAUTHORIZED);

    let owner = signup_creator(&app, "owner@example.com").await;
    let mut limited = false;
    for _ in 0..40 {
        let res = app
            .post("/v1/workspaces")
            .jar(&owner)
            .json(json!({"name": "x"}))
            .send()
            .await;
        if res.status == StatusCode::TOO_MANY_REQUESTS {
            limited = true;
            break;
        }
    }
    assert!(limited, "changing runs out");

    let page = recorded();
    assert!(
        series(
            &page,
            &["webhook_events_total{", "outcome=\"bad_signature\""]
        )
        .is_some_and(|n| n >= 1.0),
        "{page}"
    );
    assert!(
        series(
            &page,
            &["rate_limit_rejections_total{", "policy=\"workspace_write\""]
        )
        .is_some_and(|n| n >= 1.0),
        "{page}"
    );
}

// ---- the operator's files agree with the code ----------------------------------------------------------------------

fn repo_file(path: &str) -> String {
    std::fs::read_to_string(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|err| panic!("{path}: {err}"))
}

/// The metric names a PromQL expression asks for: what is left after labels, strings, `by (...)` lists, functions and
/// keywords are taken away. Histogram suffixes count as their base metric.
fn metrics_asked_for(expr: &str) -> std::collections::BTreeSet<String> {
    let mut text = String::new();
    let (mut depth, mut quoted) = (0, false);
    for c in expr.chars() {
        match c {
            '"' => quoted = !quoted,
            '{' | '[' if !quoted => depth += 1,
            '}' | ']' if !quoted => depth -= 1,
            _ if quoted || depth > 0 => {}
            _ => text.push(c),
        }
    }
    let mut cleaned = String::new();
    let mut rest = text.as_str();
    while let Some(start) = ["by", "without"]
        .iter()
        .filter_map(|word| rest.find(&format!("{word} (")))
        .min()
    {
        cleaned.push_str(&rest[..start]);
        rest = &rest[start..];
        rest = rest.find(')').map_or("", |end| &rest[end + 1..]);
    }
    cleaned.push_str(rest);
    const WORDS: &[&str] = &[
        "and", "or", "unless", "on", "ignoring", "bool", "offset", "up",
    ];
    let mut found = std::collections::BTreeSet::new();
    let bytes: Vec<char> = cleaned.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == '_' {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric() || bytes[i] == '_' || bytes[i] == ':')
            {
                i += 1;
            }
            let word: String = bytes[start..i].iter().collect();
            let next = bytes[i..].iter().find(|c| !c.is_whitespace());
            if next != Some(&'(') && !WORDS.contains(&word.as_str()) {
                let base = ["_bucket", "_sum", "_count"]
                    .iter()
                    .find_map(|suffix| word.strip_suffix(suffix))
                    .unwrap_or(&word);
                found.insert(base.to_owned());
            }
        } else {
            i += 1;
        }
    }
    found
}

#[test]
fn the_alert_rules_and_the_dashboard_only_ask_for_metrics_the_services_emit() {
    let known: std::collections::BTreeSet<&str> =
        zeno_api::observability::METRICS.iter().copied().collect();
    let mut asked = Vec::new();
    for line in repo_file("deploy/observability/prometheus-alerts.yml").lines() {
        if let Some(expr) = line.trim().strip_prefix("expr: ") {
            asked.push(("an alert rule", expr.to_owned()));
        }
    }
    let dashboard: serde_json::Value = serde_json::from_str(&repo_file(
        "deploy/observability/grafana/zeno-overview.json",
    ))
    .expect("the dashboard is JSON");
    for panel in dashboard["panels"].as_array().expect("panels") {
        for target in panel["targets"].as_array().expect("targets") {
            asked.push((
                "a dashboard panel",
                target["expr"].as_str().expect("an expression").to_owned(),
            ));
        }
    }
    assert!(
        asked.len() >= 20,
        "found only {} expressions: the parser is not reading the files",
        asked.len()
    );
    for (whose, expr) in &asked {
        let names = metrics_asked_for(expr);
        // `up` is Prometheus's own metric, not one of ours.
        assert!(
            !names.is_empty() || expr.starts_with("up{"),
            "{whose} asks for no metric at all: {expr}"
        );
        for name in names {
            assert!(
                known.contains(name.as_str()),
                "{whose} asks for {name:?}, which no service emits: {expr}"
            );
        }
    }
}

#[test]
fn every_alert_has_a_runbook_entry_that_the_alert_points_at() {
    let rules = repo_file("deploy/observability/prometheus-alerts.yml");
    let runbook = repo_file("docs/runbooks/observability.md");
    let alerts: Vec<&str> = rules
        .lines()
        .filter_map(|line| line.trim().strip_prefix("- alert: "))
        .collect();
    assert!(alerts.len() >= 10, "found {} alerts", alerts.len());
    for alert in &alerts {
        assert!(
            runbook
                .lines()
                .any(|line| line.trim() == format!("### {alert}")),
            "{alert} has no entry in docs/runbooks/observability.md"
        );
        assert!(
            rules.contains(&format!(
                "runbook: docs/runbooks/observability.md#{}",
                alert.to_lowercase()
            )),
            "{alert} does not link to its entry"
        );
    }
    // And the other way round: an entry for an alert that no longer exists is a stale page.
    for heading in runbook.lines().filter_map(|line| line.strip_prefix("### ")) {
        assert!(
            alerts.contains(&heading.trim()),
            "the runbook has an entry for {heading:?}, which is not an alert"
        );
    }
}

#[test]
fn the_expression_reader_finds_the_metric_and_not_its_labels_functions_or_keywords() {
    let names = metrics_asked_for(
        r#"histogram_quantile(0.99, sum by (le, kind) (rate(worker_job_seconds_bucket{service="worker",outcome=~"done|x"}[1h]))) / on() jobs_pending > 3"#,
    );
    assert_eq!(
        names.into_iter().collect::<Vec<_>>(),
        ["jobs_pending", "worker_job_seconds"]
    );
    assert!(
        metrics_asked_for(r#"up{job=~"zeno-.*"} == 0"#).is_empty(),
        "up is Prometheus's own"
    );
}
