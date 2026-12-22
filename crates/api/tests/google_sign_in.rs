//! Signing in with Google, from the start page to the account, against a stand-in for Google's token endpoint.

mod common;

use std::collections::HashMap;

use axum::http::{Method, StatusCode};
use common::contract::Contract;
use common::*;
use serde_json::{json, Value};
use sqlx::PgPool;
use zeno_api::auth::google::claims::unsigned_token;
use zeno_api::auth::google::service::challenge;
use zeno_api::auth::google::FakeGoogle;

macro_rules! db_test {
    ($(#[$meta:meta])* async fn $name:ident($pool:ident: PgPool) $body:block) => {
        #[sqlx::test(migrator = "zeno_core::db::MIGRATOR")]
        $(#[$meta])*
        async fn $name($pool: PgPool) $body
    };
}

/// A sign-in on its way to Google: what Google's page was asked, and this browser's cookies.
struct Flow {
    state: String,
    nonce: String,
    challenge: String,
    redirect_uri: String,
    jar: Jar,
}

fn location(res: &Res) -> String {
    res.headers["location"].to_str().unwrap().to_owned()
}

fn cookie(res: &Res, name: &str) -> Option<String> {
    res.set_cookies()
        .into_iter()
        .find(|c| c.starts_with(&format!("{name}=")))
}

async fn start(app: &App, query: &str, jar: &Jar) -> (Flow, Res) {
    let res = app
        .get(&format!("/v1/auth/google/start{query}"))
        .jar(jar)
        .send()
        .await;
    assert_eq!(res.status, StatusCode::SEE_OTHER, "{:?}", res.body);
    let url = url::Url::parse(&location(&res)).unwrap();
    let asked: HashMap<String, String> = url.query_pairs().into_owned().collect();
    let mut jar = jar.clone();
    jar.apply(&res);
    let flow = Flow {
        state: asked.get("state").cloned().unwrap_or_default(),
        nonce: asked.get("nonce").cloned().unwrap_or_default(),
        challenge: asked.get("code_challenge").cloned().unwrap_or_default(),
        redirect_uri: asked.get("redirect_uri").cloned().unwrap_or_default(),
        jar,
    };
    (flow, res)
}

/// The ID token Google would send for this person, answering `nonce`.
fn id_token(nonce: &str, sub: &str, email: &str, verified: bool, extra: Value) -> String {
    let now = chrono::Utc::now().timestamp();
    let mut claims = json!({
        "iss": "https://accounts.google.com",
        "aud": GOOGLE_CLIENT_ID,
        "azp": GOOGLE_CLIENT_ID,
        "sub": sub,
        "email": email,
        "email_verified": verified,
        "name": "Asha Rao",
        "iat": now,
        "exp": now + 3600,
        "nonce": nonce,
    });
    for (key, value) in extra.as_object().into_iter().flatten() {
        claims[key] = value.clone();
    }
    unsigned_token(&claims)
}

/// Starts a sign-in and comes back with the token `token` builds for its nonce (none: Google refuses the code), or
/// with `query` in place of a code. Returns where the browser was sent.
async fn try_token(
    app: &App,
    google: &FakeGoogle,
    token: impl Fn(&str) -> Option<String>,
    query: &str,
) -> String {
    let (flow, _) = start(app, "?next=%2Fcourses", &Jar::default()).await;
    let code = format!("c{}", &flow.state[..10]);
    match token(&flow.nonce) {
        Some(token) => google.answer(&code, token),
        None => google.refuse(&code),
    }
    let uri = if query.is_empty() {
        format!("/v1/auth/google/callback?code={code}&state={}", flow.state)
    } else {
        format!("/v1/auth/google/callback?{query}&state={}", flow.state)
    };
    location(&app.get(&uri).jar(&flow.jar).send().await)
}

/// A token that works, changed by `extra`.
fn changed(extra: Value) -> impl Fn(&str) -> Option<String> {
    move |nonce| Some(id_token(nonce, "g-2", "x@gmail.com", true, extra.clone()))
}

async fn come_back(app: &App, flow: &Flow, code: &str) -> Res {
    app.get(&format!(
        "/v1/auth/google/callback?code={code}&state={}",
        flow.state
    ))
    .jar(&flow.jar)
    .send()
    .await
}

/// Starts a sign-in and comes back from Google as `email` (Google id `sub`).
async fn google_sign_in(
    app: &App,
    google: &FakeGoogle,
    sub: &str,
    email: &str,
    verified: bool,
    extra: Value,
) -> (Res, Jar) {
    let (flow, _) = start(app, "", &Jar::default()).await;
    let code = format!("code-for-{sub}-{}", &flow.state[..8]);
    google.answer(&code, id_token(&flow.nonce, sub, email, verified, extra));
    let res = come_back(app, &flow, &code).await;
    let mut jar = flow.jar.clone();
    jar.apply(&res);
    (res, jar)
}

async fn finish_signup(app: &App, jar: &Jar, body: Value) -> Res {
    app.post("/v1/auth/google/complete")
        .jar(jar)
        .json(body)
        .send()
        .await
}

fn finished(name: &str) -> Value {
    json!({"name": name, "role": "creator", "age_confirmed": true})
}

async fn identities(pool: &PgPool, email: &str) -> i64 {
    sqlx::query_scalar(
        "select count(*) from oauth_identities i join users u on u.id = i.user_id where u.email = $1",
    )
    .bind(email)
    .fetch_one(pool)
    .await
    .unwrap()
}

db_test! {
    async fn someone_new_makes_an_account_with_google_and_comes_back_to_it(pool: PgPool) {
        let (app, google) = app_with_google(pool.clone());

        // Off to Google, with everything the code flow needs.
        let (flow, res) = start(&app, "?next=%2Fs%2Fabc", &Jar::default()).await;
        let page = location(&res);
        assert!(page.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"), "{page}");
        for wanted in ["response_type=code", "scope=openid+email+profile", "code_challenge_method=S256", "prompt=select_account"] {
            assert!(page.contains(wanted), "{wanted} in {page}");
        }
        assert!(page.contains(&format!("client_id={}", GOOGLE_CLIENT_ID)));
        assert_eq!(flow.redirect_uri, format!("{ORIGIN}/v1/auth/google/callback"));
        assert_eq!(flow.state.len(), 43);
        let state_cookie = cookie(&res, "zeno_gs").expect("the state is kept in the browser");
        for attribute in ["HttpOnly", "SameSite=Lax", "Path=/v1/auth/google", "Max-Age=600"] {
            assert!(state_cookie.contains(attribute), "{attribute} in {state_cookie}");
        }
        assert_eq!(res.headers["cache-control"], "no-store");

        // Back from Google: nobody has the address, so the account is finished on the web app.
        google.answer("first-code", id_token(&flow.nonce, "g-asha", "Asha.Rao@gmail.com", true, json!({})));
        let back = come_back(&app, &flow, "first-code").await;
        assert_eq!(back.status, StatusCode::SEE_OTHER);
        assert_eq!(location(&back), format!("{ORIGIN}/register/google"));
        assert_eq!(back.headers["referrer-policy"], "no-referrer");
        let asked = google.asked();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].code, "first-code");
        assert_eq!(challenge(&asked[0].verifier), flow.challenge, "the verifier answers the challenge");
        assert_eq!(asked[0].redirect_uri, flow.redirect_uri);
        assert!(cookie(&back, "zeno_gs").unwrap().contains("Max-Age=0"), "the attempt is over");
        assert!(cookie(&back, "zeno_at").is_none(), "nobody is signed in yet");
        let mut jar = flow.jar.clone();
        jar.apply(&back);

        let pending = app.get("/v1/auth/google/pending").jar(&jar).send().await;
        assert_eq!(pending.status, StatusCode::OK);
        assert_eq!(pending.body, json!({"email": "asha.rao@gmail.com", "name": "Asha Rao"}));

        // No account without the age statement.
        let young = finish_signup(&app, &jar, json!({"name": "Asha Rao"})).await;
        assert_eq!(young.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(young.body["error"]["fields"][0]["field"], "age_confirmed");

        let made = finish_signup(&app, &jar, finished("Asha Rao")).await;
        assert_eq!(made.status, StatusCode::OK, "{:?}", made.body);
        assert_eq!(made.body["next"], "/s/abc");
        assert_eq!(made.body["user"]["email"], "asha.rao@gmail.com");
        assert_eq!(made.body["user"]["email_verified"], true);
        assert_eq!(made.body["user"]["role"], "creator");
        assert!(cookie(&made, "zeno_gp").unwrap().contains("Max-Age=0"));
        jar.apply(&made);
        let me = app.get("/v1/auth/me").jar(&jar).send().await;
        assert_eq!(me.status, StatusCode::OK);
        let ways = app.get("/v1/auth/connections").jar(&jar).send().await;
        assert_eq!(ways.body["password"], false);
        assert_eq!(ways.body["google"]["email"], "asha.rao@gmail.com");
        // The sign-up was used: it cannot make a second account.
        assert_eq!(finish_signup(&app, &jar, finished("Asha Rao")).await.status, StatusCode::NOT_FOUND);
        // No password was set, so none signs in.
        assert_eq!(login(&app, "asha.rao@gmail.com", "").await.status, StatusCode::UNAUTHORIZED);

        // Next time Google says who it is, that is enough.
        let (again, _) = google_sign_in(&app, &google, "g-asha", "asha.rao@gmail.com", true, json!({})).await;
        assert_eq!(location(&again), format!("{ORIGIN}/library"));
        assert!(cookie(&again, "zeno_at").is_some() && cookie(&again, "zeno_rt").is_some());
        // Even with another address, and one Google has not verified: Google's id for the person decides.
        let (moved, _) = google_sign_in(&app, &google, "g-asha", "asha@new-job.example", false, json!({})).await;
        assert_eq!(location(&moved), format!("{ORIGIN}/library"));
        assert_eq!(count(&pool, "select count(*) from users").await, 1);

        app.settle().await;
        let kinds: Vec<String> = sqlx::query_scalar("select kind from auth_events order by created_at, id")
            .fetch_all(&pool).await.unwrap();
        for kind in ["signed_up", "google_connected", "google_sign_in"] {
            assert!(kinds.contains(&kind.to_owned()), "{kind} in {kinds:?}");
        }
    }
}

db_test! {
    async fn a_sign_in_must_come_back_to_the_browser_that_started_it_once(pool: PgPool) {
        let (app, google) = app_with_google(pool);
        let (flow, _) = start(&app, "", &Jar::default()).await;
        google.answer("code", id_token(&flow.nonce, "g-1", "someone@gmail.com", true, json!({})));

        // Another browser (no cookie), or the state of another attempt: refused before Google is asked anything.
        let elsewhere = app.get(&format!("/v1/auth/google/callback?code=code&state={}", flow.state)).send().await;
        assert_eq!(location(&elsewhere), format!("{ORIGIN}/login?error=google_expired"));
        let (other, _) = start(&app, "", &Jar::default()).await;
        let crossed = app.get(&format!("/v1/auth/google/callback?code=code&state={}", other.state)).jar(&flow.jar).send().await;
        assert_eq!(location(&crossed), format!("{ORIGIN}/login?error=google_expired"));
        let twice = app.get(&format!("/v1/auth/google/callback?code=code&state={0}&state={0}", flow.state)).jar(&flow.jar).send().await;
        assert_eq!(location(&twice), format!("{ORIGIN}/login?error=google_expired"));
        assert!(google.asked().is_empty());

        // Its own browser gets in, once.
        let first = come_back(&app, &flow, "code").await;
        assert_eq!(location(&first), format!("{ORIGIN}/register/google"));
        let replay = come_back(&app, &flow, "code").await;
        assert_eq!(location(&replay), format!("{ORIGIN}/login?error=google_expired"));

        // Ten minutes is all an attempt has.
        let (late, _) = start(&app, "?next=%2Fcourses", &Jar::default()).await;
        sqlx::query("update oauth_sign_in_flows set expires_at = now() - interval '1 second'").execute(&app.pool).await.unwrap();
        let slow = come_back(&app, &late, "code").await;
        assert_eq!(location(&slow), format!("{ORIGIN}/login?error=google_expired"));
        assert_eq!(count(&app.pool, "select count(*) from oauth_sign_in_flows").await, 1, "spent either way: only the other attempt is left");
        let purged = zeno_api::auth::repo::purge_expired(&app.pool).await.unwrap();
        assert_eq!(purged.sign_in_flows, 1, "and the sweep takes it");
    }
}

db_test! {
    async fn what_google_says_is_checked_before_it_is_believed(pool: PgPool) {
        let (app, google) = app_with_google(pool);
        let failed = format!("{ORIGIN}/login?error=google_failed&next=%2Fcourses");
        // Google turned the code down, or never answered.
        assert_eq!(try_token(&app, &google, |_| None, "").await, failed);
        let (flow, _) = start(&app, "?next=%2Fcourses", &Jar::default()).await;
        google.fail("down");
        assert_eq!(location(&come_back(&app, &flow, "down").await), failed);
        // The person said no on Google's page.
        assert_eq!(
            try_token(&app, &google, |_| None, "error=access_denied").await,
            format!("{ORIGIN}/login?error=google_cancelled&next=%2Fcourses")
        );
        // A token for another sign-in, another client, or from someone other than Google. Each differs from one that
        // works (the last) in one claim.
        assert_eq!(try_token(&app, &google, changed(json!({"nonce": "someone-elses-nonce"})), "").await, failed);
        assert_eq!(try_token(&app, &google, changed(json!({"aud": "other.apps.googleusercontent.com", "azp": null})), "").await, failed);
        assert_eq!(try_token(&app, &google, changed(json!({"azp": "other.apps.googleusercontent.com"})), "").await, failed);
        assert_eq!(try_token(&app, &google, changed(json!({"iss": "https://evil.example"})), "").await, failed);
        assert_eq!(try_token(&app, &google, changed(json!({"exp": 1_000_000})), "").await, failed);
        assert_eq!(try_token(&app, &google, |_| Some("not a token".into()), "").await, failed);
        assert_eq!(
            try_token(&app, &google, changed(json!({})), "").await,
            format!("{ORIGIN}/register/google"),
            "the same token, unchanged, is believed"
        );
        sqlx::query("delete from oauth_pending_signups").execute(&app.pool).await.unwrap();
        // An address Google has not verified does not make an account.
        assert_eq!(
            try_token(&app, &google, |nonce| Some(id_token(nonce, "g-3", "new@gmail.com", false, json!({}))), "").await,
            format!("{ORIGIN}/login?error=google_unverified&next=%2Fcourses")
        );
        assert_eq!(count(&app.pool, "select count(*) from oauth_pending_signups").await, 0);
        assert_eq!(count(&app.pool, "select count(*) from users").await, 0);
    }
}

db_test! {
    async fn an_existing_account_is_joined_only_when_google_answers_for_its_mailbox(pool: PgPool) {
        let (app, google) = app_with_google(pool.clone());

        // A Gmail address: Google runs the mailbox, so the person holding it may have the account.
        signup_verified(&app, "asha@gmail.com").await;
        app.settle().await;
        let before = app.mailer.sent().len();
        let (joined, _) = google_sign_in(&app, &google, "g-asha", "asha@gmail.com", true, json!({})).await;
        assert_eq!(location(&joined), format!("{ORIGIN}/library"));
        assert!(cookie(&joined, "zeno_at").is_some());
        assert_eq!(identities(&pool, "asha@gmail.com").await, 1);
        let mails = app.mailer.wait_for(before + 1).await;
        assert!(mails[before].subject.contains("Google sign-in was added"), "{:?}", mails[before].subject);
        assert!(mails[before].text.contains("asha@gmail.com"));
        assert_eq!(login(&app, "asha@gmail.com", PASSWORD).await.status, StatusCode::OK, "the password still works");

        // An address Google verified once but does not run: the mailbox may be someone else's by now.
        signup_verified(&app, "teacher@school.example").await;
        let (refused, _) = google_sign_in(&app, &google, "g-teacher", "teacher@school.example", true, json!({})).await;
        assert_eq!(location(&refused), format!("{ORIGIN}/login?error=google_link_required"));
        assert!(cookie(&refused, "zeno_at").is_none());
        assert_eq!(identities(&pool, "teacher@school.example").await, 0);
        // The same address, from the school's own Google Workspace: Google answers for it.
        let (workspace, _) = google_sign_in(&app, &google, "g-teacher", "teacher@school.example", true, json!({"hd": "school.example"})).await;
        assert_eq!(location(&workspace), format!("{ORIGIN}/library"));

        // An account another Google account already signs in to is not taken over by a new one with its address.
        let (newcomer, _) = google_sign_in(&app, &google, "g-asha-2", "asha@gmail.com", true, json!({})).await;
        assert_eq!(location(&newcomer), format!("{ORIGIN}/login?error=google_link_required"));

        // A restricted account stays out.
        signup_verified(&app, "banned@gmail.com").await;
        sqlx::query("update users set suspended_at = now(), suspension_kind = 'suspended' where email = 'banned@gmail.com'").execute(&pool).await.unwrap();
        let (restricted, _) = google_sign_in(&app, &google, "g-banned", "banned@gmail.com", true, json!({})).await;
        assert_eq!(location(&restricted), format!("{ORIGIN}/login?error=account_restricted"));
        assert_eq!(identities(&pool, "banned@gmail.com").await, 0);
        app.settle().await;
        let refusals = count(&pool, "select count(*) from auth_events where kind = 'google_refused'").await;
        assert!(refusals >= 2, "{refusals}");
    }
}

db_test! {
    async fn an_account_nobody_verified_goes_to_whoever_holds_the_mailbox(pool: PgPool) {
        let (app, google) = app_with_google(pool.clone());
        // Someone registers the address first and never verifies it, hoping to get in once its owner arrives.
        let token = signup(&app, "victim@gmail.com").await;
        let (claimed, _) = google_sign_in(&app, &google, "g-victim", "victim@gmail.com", true, json!({})).await;
        assert_eq!(location(&claimed), format!("{ORIGIN}/library"));
        assert!(cookie(&claimed, "zeno_at").is_some());
        // The squatter's password is gone, and so is the link that would have verified it.
        assert_eq!(login(&app, "victim@gmail.com", PASSWORD).await.status, StatusCode::UNAUTHORIZED);
        assert_eq!(verify(&app, &token).await.status, StatusCode::OK, "verifying again changes nothing it did not");
        let hash: String = sqlx::query_scalar("select password_hash from users where email = 'victim@gmail.com'")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(hash, "");
    }
}

db_test! {
    async fn google_is_connected_and_disconnected_from_settings(pool: PgPool) {
        let (app, google) = app_with_google(pool.clone());
        let jar = signup_verified(&app, "maker@school.example").await;
        let connect = |password: &'static str| app.post("/v1/auth/google/connect").jar(&jar).json(json!({"password": password})).send();

        let wrong = connect("not the password at all").await;
        assert_eq!(wrong.status, StatusCode::FORBIDDEN);
        assert_eq!(wrong.code(), "wrong_password");
        let started = connect(PASSWORD).await;
        assert_eq!(started.status, StatusCode::OK, "{:?}", started.body);
        let page = url::Url::parse(started.body["url"].as_str().unwrap()).unwrap();
        let asked: HashMap<String, String> = page.query_pairs().into_owned().collect();
        let mut browser = jar.clone();
        browser.apply(&started);
        let flow = Flow {
            state: asked["state"].clone(),
            nonce: asked["nonce"].clone(),
            challenge: asked["code_challenge"].clone(),
            redirect_uri: asked["redirect_uri"].clone(),
            jar: browser,
        };
        // Any address will do: the person proved who they are with their password.
        google.answer("connect", id_token(&flow.nonce, "g-maker", "maker.personal@gmail.com", true, json!({})));
        let back = come_back(&app, &flow, "connect").await;
        assert_eq!(location(&back), format!("{ORIGIN}/settings?google=connected"));
        let ways = app.get("/v1/auth/connections").jar(&jar).send().await;
        assert_eq!(ways.body["password"], true);
        assert_eq!(ways.body["google"]["email"], "maker.personal@gmail.com");
        let again = connect(PASSWORD).await;
        assert_eq!(again.code(), "google_already_connected");

        // That Google account now signs in here, and cannot be connected to anyone else.
        let (signed_in, _) = google_sign_in(&app, &google, "g-maker", "maker.personal@gmail.com", true, json!({})).await;
        assert_eq!(location(&signed_in), format!("{ORIGIN}/library"));
        let other = signup_verified(&app, "other@school.example").await;
        let res = app.post("/v1/auth/google/connect").jar(&other).json(json!({"password": PASSWORD})).send().await;
        let page = url::Url::parse(res.body["url"].as_str().unwrap()).unwrap();
        let asked: HashMap<String, String> = page.query_pairs().into_owned().collect();
        let mut browser = other.clone();
        browser.apply(&res);
        let flow = Flow { state: asked["state"].clone(), nonce: asked["nonce"].clone(), challenge: String::new(), redirect_uri: String::new(), jar: browser };
        google.answer("steal", id_token(&flow.nonce, "g-maker", "maker.personal@gmail.com", true, json!({})));
        assert_eq!(location(&come_back(&app, &flow, "steal").await), format!("{ORIGIN}/settings?google=google_in_use"));

        // Disconnecting: safe to repeat.
        let gone = app.req(Method::DELETE, "/v1/auth/google").jar(&jar).send().await;
        assert_eq!(gone.status, StatusCode::NO_CONTENT);
        assert_eq!(app.req(Method::DELETE, "/v1/auth/google").jar(&jar).send().await.status, StatusCode::NO_CONTENT);
        let ways = app.get("/v1/auth/connections").jar(&jar).send().await;
        assert_eq!(ways.body["google"], Value::Null);
        app.settle().await;
        assert_eq!(count(&pool, "select count(*) from auth_events where kind = 'google_disconnected'").await, 1);

        // An account made with Google keeps it: it is the only way in.
        let (made, browser) = google_sign_in(&app, &google, "g-new", "new.person@gmail.com", true, json!({})).await;
        assert_eq!(location(&made), format!("{ORIGIN}/register/google"));
        let mut fresh = browser.clone();
        fresh.apply(&finish_signup(&app, &browser, finished("New Person")).await);
        let kept = app.req(Method::DELETE, "/v1/auth/google").jar(&fresh).send().await;
        assert_eq!(kept.status, StatusCode::CONFLICT);
        assert_eq!(kept.code(), "password_required");
    }
}

db_test! {
    async fn a_sign_up_that_lost_its_address_meanwhile_is_told_to_sign_in(pool: PgPool) {
        let (app, google) = app_with_google(pool.clone());
        let (_, jar) = google_sign_in(&app, &google, "g-late", "late@gmail.com", true, json!({})).await;
        // Someone made an account with the address while the form was open.
        signup(&app, "late@gmail.com").await;
        let clash = finish_signup(&app, &jar, finished("Late Comer")).await;
        assert_eq!(clash.status, StatusCode::CONFLICT);
        assert_eq!(clash.code(), "email_taken");
        // Google answers for a Gmail address, so signing in with Google claims it now.
        let (claimed, _) = google_sign_in(&app, &google, "g-late", "late@gmail.com", true, json!({})).await;
        assert_eq!(location(&claimed), format!("{ORIGIN}/library"));

        // Two tabs finishing the same Google sign-up: the second signs in to the account the first made.
        let (_, first) = google_sign_in(&app, &google, "g-tabs", "tabs@gmail.com", true, json!({})).await;
        let (_, second) = google_sign_in(&app, &google, "g-tabs", "tabs@gmail.com", true, json!({})).await;
        assert_eq!(finish_signup(&app, &first, finished("Tab One")).await.status, StatusCode::OK);
        let other_tab = finish_signup(&app, &second, finished("Tab Two")).await;
        assert_eq!(other_tab.status, StatusCode::OK, "{:?}", other_tab.body);
        assert_eq!(other_tab.body["user"]["name"], "Tab One");
        assert_eq!(count(&pool, "select count(*) from users where email = 'tabs@gmail.com'").await, 1);

        // Fifteen minutes to finish.
        let (_, slow) = google_sign_in(&app, &google, "g-slow", "slow@gmail.com", true, json!({})).await;
        sqlx::query("update oauth_pending_signups set expires_at = now() - interval '1 second'").execute(&pool).await.unwrap();
        assert_eq!(app.get("/v1/auth/google/pending").jar(&slow).send().await.status, StatusCode::NOT_FOUND);
        assert_eq!(finish_signup(&app, &slow, finished("Slow Poke")).await.code(), "no_pending_signup");
        let purged = zeno_api::auth::repo::purge_expired(&pool).await.unwrap();
        assert!(purged.sign_in_flows >= 1, "{purged:?}");
        assert_eq!(count(&pool, "select count(*) from oauth_pending_signups where expires_at <= now()").await, 0);
    }
}

db_test! {
    async fn where_a_sign_in_goes_afterwards_is_always_on_the_web_app(pool: PgPool) {
        let (app, google) = app_with_google(pool);
        signup_verified(&app, "asha@gmail.com").await;
        for (n, (next, lands)) in [
            ("%2Fs%2Fabc%3Ft%3D12", "/s/abc?t=12"),
            ("%2F%2Fevil.example", "/library"),
            ("https%3A%2F%2Fevil.example", "/library"),
            ("%2Fv1%2Fauth%2Flogout", "/library"),
        ]
        .into_iter()
        .enumerate()
        {
            let (flow, _) = start(&app, &format!("?next={next}"), &Jar::default()).await;
            let code = format!("code-{n}");
            google.answer(&code, id_token(&flow.nonce, "g-asha", "asha@gmail.com", true, json!({})));
            let res = come_back(&app, &flow, &code).await;
            assert_eq!(location(&res), format!("{ORIGIN}{lands}"), "{next}");
        }
    }
}

db_test! {
    async fn without_google_settings_the_sign_in_page_offers_none(pool: PgPool) {
        let app = app(pool);
        assert_eq!(app.get("/v1/auth/providers").send().await.body, json!({"google": false}));
        let res = app.get("/v1/auth/google/start?next=%2Fcourses").send().await;
        assert_eq!(location(&res), format!("{ORIGIN}/login?error=google_unavailable&next=%2Fcourses"));
        let back = app.get("/v1/auth/google/callback?code=x&state=y").send().await;
        assert_eq!(location(&back), format!("{ORIGIN}/login?error=google_unavailable"));
        let jar = signup_verified(&app, "asha@example.com").await;
        let connect = app.post("/v1/auth/google/connect").jar(&jar).json(json!({"password": PASSWORD})).send().await;
        assert_eq!(connect.status, StatusCode::NOT_FOUND);
        assert_eq!(connect.code(), "google_unavailable");
    }
}

db_test! {
    async fn erasing_an_account_removes_its_google_sign_in_and_the_export_lists_it(pool: PgPool) {
        let (app, google) = app_with_google(pool.clone());
        let (_, jar) = google_sign_in(&app, &google, "g-erase", "erase.me@gmail.com", true, json!({})).await;
        let made = finish_signup(&app, &jar, finished("Erase Me")).await;
        let user: uuid::Uuid = made.body["user"]["id"].as_str().unwrap().parse().unwrap();

        let export: String = sqlx::query_scalar(include_str!("../src/privacy/export.sql"))
            .bind(user).fetch_one(&pool).await.unwrap();
        let export: Value = serde_json::from_str(&export).unwrap();
        assert_eq!(export["sign_in_connections"][0]["provider"], "google");
        assert_eq!(export["sign_in_connections"][0]["email"], "erase.me@gmail.com");
        assert!(!export.to_string().contains("g-erase"), "Google's id for the person stays out of the export");

        app.settle().await;
        sqlx::query("insert into account_erasures (user_id, due_at) values ($1, now() - interval '1 minute')")
            .bind(user).execute(&pool).await.unwrap();
        sqlx::query("select erase_account_data($1)").bind(user).execute(&pool).await.unwrap();
        assert_eq!(count(&pool, "select count(*) from oauth_identities").await, 0);
        // And Google signing in again finds nobody: a new account, from the start.
        let (fresh, _) = google_sign_in(&app, &google, "g-erase", "erase.me@gmail.com", true, json!({})).await;
        assert_eq!(location(&fresh), format!("{ORIGIN}/register/google"));
        let refused = sqlx::query("insert into oauth_identities (user_id, provider, subject) values ($1, 'google', 'g-back')")
            .bind(user).execute(&pool).await;
        assert!(refused.is_err(), "nothing connects Google to an erased account");
    }
}

db_test! {
    async fn every_google_response_is_one_the_document_promises(pool: PgPool) {
        let (app, google) = app_with_google(pool.clone());
        let contract = Contract::new();

        contract.check("get", "/v1/auth/providers", &app.get("/v1/auth/providers").send().await);
        let (_, started) = start(&app, "", &Jar::default()).await;
        contract.check("get", "/v1/auth/google/start", &started);
        let (back, jar) = google_sign_in(&app, &google, "g-doc", "doc@gmail.com", true, json!({})).await;
        contract.check("get", "/v1/auth/google/callback", &back);

        let pending = "/v1/auth/google/pending";
        contract.check("get", pending, &app.get(pending).jar(&jar).send().await);
        contract.check("get", pending, &app.get(pending).send().await);

        let complete = "/v1/auth/google/complete";
        contract.check("post", complete, &finish_signup(&app, &Jar::default(), finished("Doc Person")).await);
        contract.check("post", complete, &finish_signup(&app, &jar, json!({"name": "x"})).await);
        let made = finish_signup(&app, &jar, finished("Doc Person")).await;
        assert_eq!(made.status, StatusCode::OK);
        contract.check("post", complete, &made);
        let (_, late) = google_sign_in(&app, &google, "g-late", "late@gmail.com", true, json!({})).await;
        signup(&app, "late@gmail.com").await;
        let clash = finish_signup(&app, &late, finished("Late Person")).await;
        assert_eq!(clash.status, StatusCode::CONFLICT);
        contract.check("post", complete, &clash);

        let mut google_only = jar.clone();
        google_only.apply(&made);
        let connections = "/v1/auth/connections";
        contract.check("get", connections, &app.get(connections).jar(&google_only).send().await);
        contract.check("get", connections, &app.get(connections).send().await);

        let disconnect = "/v1/auth/google";
        let kept = app.req(Method::DELETE, disconnect).jar(&google_only).send().await;
        assert_eq!(kept.status, StatusCode::CONFLICT);
        contract.check("delete", disconnect, &kept);
        contract.check("delete", disconnect, &app.req(Method::DELETE, disconnect).send().await);

        let connect = "/v1/auth/google/connect";
        let with_password = signup_verified(&app, "pw@school.example").await;
        let ask = |jar: Option<&Jar>, password: &str| {
            let mut req = app.post(connect).json(json!({"password": password}));
            if let Some(jar) = jar {
                req = req.jar(jar);
            }
            req.send()
        };
        let wrong = ask(Some(&with_password), "not the password at all").await;
        assert_eq!(wrong.code(), "wrong_password");
        contract.check("post", connect, &wrong);
        contract.check("post", connect, &ask(None, PASSWORD).await);
        let ok = ask(Some(&with_password), PASSWORD).await;
        assert_eq!(ok.status, StatusCode::OK);
        contract.check("post", connect, &ok);
        let already = ask(Some(&google_only), PASSWORD).await;
        assert_eq!(already.code(), "google_already_connected");
        contract.check("post", connect, &already);
        let mut limited = None;
        for _ in 0..6 {
            let res = ask(Some(&with_password), "still not the password").await;
            if res.status == StatusCode::TOO_MANY_REQUESTS {
                limited = Some(res);
                break;
            }
        }
        contract.check("post", connect, &limited.expect("connecting runs out"));
        let off = common::app(pool.clone());
        let off_jar = signup_verified(&off, "off@school.example").await;
        let unavailable = off.post(connect).jar(&off_jar).json(json!({"password": PASSWORD})).send().await;
        assert_eq!(unavailable.status, StatusCode::NOT_FOUND);
        contract.check("post", connect, &unavailable);

        let gone = app.req(Method::DELETE, disconnect).jar(&with_password).send().await;
        assert_eq!(gone.status, StatusCode::NO_CONTENT);
        contract.check("delete", disconnect, &gone);

        contract.provoke_common_errors(&app, "/v1/auth/google", Some(&with_password), &[]).await;
        contract.provoke_common_errors(&app, "/v1/auth/connections", Some(&with_password), &[]).await;
        contract.provoke_common_errors(&app, "/v1/auth/providers", None, &[]).await;

        // A browser with nothing waiting is told so, and spends none of the budget below: it could not make an
        // account.
        for _ in 0..12 {
            let res = finish_signup(&app, &Jar::default(), finished("Flood Person")).await;
            assert_eq!(res.status, StatusCode::NOT_FOUND);
        }
        // Accounts one network may make in an hour, shared with registering. An attempt that carries a sign-up
        // cookie counts, whether or not the sign-up is still there.
        let mut stale = Jar::default();
        stale.set("zeno_gp", "not-waiting-any-more", "/v1/auth/google");
        let mut limited = None;
        for _ in 0..12 {
            let res = finish_signup(&app, &stale, finished("Flood Person")).await;
            if res.status == StatusCode::TOO_MANY_REQUESTS {
                limited = Some(res);
                break;
            }
        }
        contract.check("post", complete, &limited.expect("making accounts runs out"));

        let mut unseen = contract.unseen("/v1/auth/google");
        unseen.extend(contract.unseen("/v1/auth/providers"));
        unseen.extend(contract.unseen("/v1/auth/connections"));
        assert!(unseen.is_empty(), "the document promises responses no test has seen: {unseen:#?}");
    }
}
