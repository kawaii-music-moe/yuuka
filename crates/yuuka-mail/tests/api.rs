//! メール機能の Web-API のテスト（認可・設定の検証・ほかの利用者から見えないこと）。
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use axum::http::StatusCode;
use serde_json::{json, Value};
use yuuka_test_support::{user, FakeAuth, TestApp, TestDb, GOOD_TOKEN};

/// 利用者 u（Bot b・Google 連携あり）と v（Bot vb）。
fn app() -> TestApp {
    let db = TestDb::migrated();
    db.seed_users(&["u", "v"]);
    db.exec(
        "INSERT INTO bots (id, user_id, name) VALUES ('b', 'u', 'B'), ('b2', 'u', 'B2'), ('vb', 'v', 'V');
         INSERT INTO user_google_accounts
           (id, user_id, email, refresh_token_encrypted, refresh_token_iv, refresh_token_tag, is_primary)
         VALUES (1, 'u', 'u@example.com', 'x', 'x', 'x', 1);",
    );
    let auth = FakeAuth::default().session("vtoken", user("v"));
    TestApp::with_auth(yuuka_mail::routes(), auth, db)
}

async fn post(app: &TestApp, uri: &str, token: &str, body: Value) -> (StatusCode, Value) {
    yuuka_test_support::send(app, "POST", uri, token, &body.to_string()).await
}

async fn get(app: &TestApp, uri: &str, token: &str) -> (StatusCode, Value) {
    let res = app.get(uri).token(token).await;
    (res.status, res.json_or_null())
}

fn seed_mail(app: &TestApp) {
    app.db().exec(
        "INSERT OR IGNORE INTO mail_settings (user_id, bot_id) VALUES ('u', 'b');
         INSERT INTO mail_messages
           (id, user_id, bot_id, account_id, provider_message_id, status, subject, sender_address, body_text)
         VALUES (7, 'u', 'b', 1, 'm7', 'skipped', 'お知らせ', 'news@example.com', '本文');",
    );
}

#[tokio::test]
async fn is_off_until_gmail_is_granted_and_the_notice_is_accepted() {
    let app = app();
    let uri = "/api/mail/settings?botId=b";
    let (status, view) = get(&app, uri, GOOD_TOKEN).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["settings"]["enabled"], false);
    assert_eq!(view["account"]["gmailGranted"], false);

    let enable = json!({ "enabled": true, "consent": true });
    let (status, _) = post(&app, uri, GOOD_TOKEN, enable.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "Gmail の許可が先");
    app.db()
        .exec("UPDATE user_google_accounts SET gmail_granted = 1");
    let (status, _) = post(&app, uri, GOOD_TOKEN, json!({ "enabled": true })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "同意が要る");
    let (status, _) = post(&app, uri, GOOD_TOKEN, enable).await;
    assert_eq!(status, StatusCode::OK);
    let (_, view) = get(&app, uri, GOOD_TOKEN).await;
    assert_eq!(view["settings"]["enabled"], true);
    assert!(view["nextDigestAt"].is_string());

    // 止めて入れ直すときは、また同意が要る。
    let (status, _) = post(&app, uri, GOOD_TOKEN, json!({ "enabled": false })).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = post(&app, uri, GOOD_TOKEN, json!({ "enabled": true })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn bad_settings_are_rejected() {
    let app = app();
    for body in [
        json!({ "digestCron": "いつも" }),
        json!({ "digestCron": "*/5 * * * *" }),
        json!({ "retentionDays": 3 }),
        json!({ "retentionDays": 9999 }),
    ] {
        let (status, _) = post(&app, "/api/mail/settings?botId=b", GOOD_TOKEN, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
}

#[tokio::test]
async fn rules_can_be_previewed_saved_and_deleted() {
    let app = app();
    seed_mail(&app);
    let rule = json!({
        "name": "お知らせ",
        "conditions": [{ "field": "from", "op": "domain", "value": "example.com" }]
    });
    let (_, preview) = post(
        &app,
        "/api/mail/rules/preview?botId=b",
        GOOD_TOKEN,
        json!({ "rule": rule }),
    )
    .await;
    assert_eq!(preview["matched"], 1);
    let (_, saved) = post(
        &app,
        "/api/mail/rules/save?botId=b",
        GOOD_TOKEN,
        json!({ "rule": rule }),
    )
    .await;
    let id = saved["id"].as_i64().unwrap();
    // 更新すると版が上がる。
    post(
        &app,
        "/api/mail/rules/save?botId=b",
        GOOD_TOKEN,
        json!({ "id": id, "rule": rule }),
    )
    .await;
    let (_, list) = get(&app, "/api/mail/rules?botId=b", GOOD_TOKEN).await;
    assert_eq!(list["rules"][0]["version"], 2);
    assert_eq!(list["rules"][0]["effect"], "skip_ai");
    // 別の Bot には出ない。
    let (_, other) = get(&app, "/api/mail/rules?botId=b2", GOOD_TOKEN).await;
    assert_eq!(other["rules"], json!([]));
    let (status, _) = post(
        &app,
        "/api/mail/rules/delete?botId=b",
        GOOD_TOKEN,
        json!({ "id": id }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn mail_is_visible_only_to_its_owner_in_its_bot() {
    let app = app();
    seed_mail(&app);
    let (status, view) = get(&app, "/api/mail/messages/7?botId=b", GOOD_TOKEN).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(view["mail"]["bodyText"], "本文");
    let (_, list) = get(
        &app,
        "/api/mail/messages?botId=b&status=skipped",
        GOOD_TOKEN,
    )
    .await;
    assert_eq!(list["messages"][0]["id"], 7);
    assert!(list["messages"][0].get("bodyText").is_none());

    for (uri, token) in [
        // 本人でも、別の Bot からは見えない。
        ("/api/mail/messages/7?botId=b2", GOOD_TOKEN),
        // ほかの利用者は、自分の Bot からも相手の Bot の指定でも見えない。
        ("/api/mail/messages/7?botId=vb", "vtoken"),
        ("/api/mail/messages/7?botId=b", "vtoken"),
    ] {
        let (status, _) = get(&app, uri, token).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri} {token}");
    }
    let (status, _) = post(
        &app,
        "/api/mail/messages/delete-all?botId=b",
        "vtoken",
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let res = app.get("/api/mail/messages?botId=b").anonymous().await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);

    let (status, _) = post(
        &app,
        "/api/mail/messages/delete-all?botId=b",
        GOOD_TOKEN,
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = get(&app, "/api/mail/messages/7?botId=b", GOOD_TOKEN).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
