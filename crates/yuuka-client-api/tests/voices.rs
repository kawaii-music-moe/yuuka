//! Bot の読み上げの声（`/api/bots/voices*`・`/api/client/voice*`）の HTTP 統合テスト（実 SQLite・実ルータ）。
//!
//! 検証: 未認証は 401・管理できる人（作成者・管理者）だけが作成・一覧・変更・削除できる（共有相手・他人は 403、
//! 未知の Bot は 404、botId 無しは 400）・選択は Bot ごとに 1 つ・PWA は Bot を使える人（作成者・共有相手）が
//! 選択中の声を読める（他人は 404）・話者条件の大きさが mask と合わなければ 400・保存数の上限で 409・
//! Bot を消すと声も消える。
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Arc;
use yuuka_test_support::TestDb;

use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use base64::Engine as _;
use secrecy::SecretString;
use serde_json::{json, Value};
use tower::ServiceExt;
use yuuka_client_api::voices::{MAX_VOICES_PER_BOT, SPEAKER_DIM};
use yuuka_core::{AuthError, GeminiError};
use yuuka_discord::RateLimiter;
use yuuka_gemini::GenerateBackend;
use yuuka_orchestrator::{ChatEngine, GeminiFactory, InMemoryRateLimiter};
use yuuka_tools::ToolRegistry;
use yuuka_types::{Role, SessionUser};
use yuuka_web::{AppState, AuthBackend, Db, WebConfig};

const ALICE: &str = "alice";
const BOB: &str = "bob";
/// 誰とも Bot を共有していないユーザー。
const EVE: &str = "eve";
const ADMIN: &str = "admin";
const BOT: &str = "bot_alice";

fn fresh_db() -> (TestDb, std::path::PathBuf) {
    let db = TestDb::migrated();
    let path = db.path().to_path_buf();
    (db, path)
}

struct FakeAuth;

#[async_trait]
impl AuthBackend for FakeAuth {
    async fn session_user(&self, token: &str) -> Result<Option<SessionUser>, AuthError> {
        Ok([ALICE, BOB, EVE, ADMIN]
            .contains(&token)
            .then(|| SessionUser {
                user_id: token.to_owned(),
                username: token.to_owned(),
                role: Role::User,
            }))
    }

    async fn desktop_user(&self, _token: &str) -> Result<Option<SessionUser>, AuthError> {
        Ok(None)
    }
}

/// 声のルートはチャットエンジンを使わない。ルータ構築のために渡すだけの、常に失敗するファクトリ。
struct UnusedFactory;

impl GeminiFactory for UnusedFactory {
    fn build(
        &self,
        _model: &str,
        _api_key: SecretString,
    ) -> Result<Arc<dyn GenerateBackend>, GeminiError> {
        Err(GeminiError::Timeout)
    }
}

/// ALICE の Bot を BOB に共有し、ADMIN を管理者にする。
fn seed(path: &std::path::Path) {
    let conn = rusqlite::Connection::open(path).expect("open seed");
    conn.execute_batch(
        "INSERT INTO users (id, username, salt, role) VALUES \
           ('alice', 'alice', '00', 'user'), ('bob', 'bob', '00', 'user'), \
           ('eve', 'eve', '00', 'user'), ('admin', 'admin', '00', 'admin'); \
         INSERT INTO bots (id, user_id, name) VALUES ('bot_alice', 'alice', 'Alice'); \
         INSERT INTO bot_shares (bot_id, owner_id, shared_user_id, status) \
           VALUES ('bot_alice', 'alice', 'bob', 'active');",
    )
    .expect("seed");
}

fn app(db: Db) -> Router {
    let engine = Arc::new(ChatEngine::new(
        db.clone(),
        None,
        ToolRegistry::new(),
        Arc::new(UnusedFactory),
        None,
        Arc::new(yuuka_mcp::NullMcpClient),
        None,
    ));
    let rate_limiter: Arc<dyn RateLimiter> = Arc::new(InMemoryRateLimiter::new(db.clone()));
    let state = AppState::new(Arc::new(FakeAuth), WebConfig::default(), db);
    yuuka_client_api::routes_with(engine, rate_limiter).with_state(state)
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(token) = token {
        builder = builder.header("cookie", format!("__Host-yuuka-session={token}"));
    }
    let body = body.map_or_else(Body::empty, |v| Body::from(v.to_string()));
    let resp = app
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    (
        status,
        to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec(),
    )
}

fn json_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or(Value::Null)
}

/// `tokens` 個の話者条件（中身はトークン番号で埋める）。
fn state_bytes(tokens: usize) -> Vec<u8> {
    (0..tokens * SPEAKER_DIM)
        .flat_map(|i| ((i / SPEAKER_DIM) as f32).to_le_bytes())
        .collect()
}

fn create_body(name: &str, tokens: usize) -> Value {
    json!({
        "name": name,
        "caption": "明るく",
        "source": "sample",
        "seconds": 12.5,
        "speakerModel": "irodori-v4.1-small",
        "mask": vec![true; tokens],
        "stateBase64": base64::engine::general_purpose::STANDARD.encode(state_bytes(tokens)),
    })
}

fn manage(path: &str) -> String {
    format!(
        "{path}{}botId={BOT}",
        if path.contains('?') { "&" } else { "?" }
    )
}

async fn create(app: &Router, name: &str, active: bool) -> String {
    let mut body = create_body(name, 2);
    body["active"] = json!(active);
    let (status, bytes) = call(
        app,
        "POST",
        &manage("/api/bots/voices"),
        Some(ALICE),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    json_of(&bytes)["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn voices_require_authentication() {
    let (db, path) = fresh_db();
    seed(&path);
    let app = app(db.db());
    for (method, uri) in [
        ("GET", manage("/api/bots/voices")),
        ("POST", manage("/api/bots/voices")),
        ("GET", format!("/api/client/voice?botId={BOT}")),
        ("GET", format!("/api/client/voice/state?botId={BOT}")),
    ] {
        let (status, _) = call(&app, method, &uri, None, Some(create_body("x", 2))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
    }
}

#[tokio::test]
async fn owner_creates_lists_fetches_updates_and_deletes() {
    let (db, path) = fresh_db();
    seed(&path);
    let app = app(db.db());

    let (status, body) = call(
        &app,
        "POST",
        &manage("/api/bots/voices"),
        Some(ALICE),
        Some(create_body("  ゆうかの声  ", 3)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let created = json_of(&body);
    let id = created["id"].as_str().unwrap().to_owned();
    assert_eq!(created["name"], "ゆうかの声");
    assert_eq!(created["tokens"], 3);
    assert_eq!(created["mask"], json!([true, true, true]));
    assert_eq!(created["speakerModel"], "irodori-v4.1-small");
    assert_eq!(created["active"], false);
    assert!(created.get("stateBase64").is_none());

    let (status, body) = call(&app, "GET", &manage("/api/bots/voices"), Some(ALICE), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_of(&body).as_array().unwrap().len(), 1);

    let (status, bytes) = call(
        &app,
        "GET",
        &manage(&format!("/api/bots/voices/{id}/state")),
        Some(ALICE),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, state_bytes(3));

    let (status, body) = call(
        &app,
        "PATCH",
        &manage(&format!("/api/bots/voices/{id}")),
        Some(ALICE),
        Some(json!({"caption": "ゆっくり"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_of(&body)["caption"], "ゆっくり");
    assert_eq!(json_of(&body)["name"], "ゆうかの声");

    let (status, _) = call(
        &app,
        "DELETE",
        &manage(&format!("/api/bots/voices/{id}")),
        Some(ALICE),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = call(&app, "GET", &manage("/api/bots/voices"), Some(ALICE), None).await;
    assert_eq!(json_of(&body), json!([]));
}

#[tokio::test]
async fn only_owner_or_admin_can_manage() {
    let (db, path) = fresh_db();
    seed(&path);
    let app = app(db.db());
    let id = create(&app, "alice", false).await;

    // 共有相手（BOB）も他人（EVE）も管理はできない。
    for user in [BOB, EVE] {
        for (method, uri, body) in [
            ("GET", manage("/api/bots/voices"), None),
            (
                "POST",
                manage("/api/bots/voices"),
                Some(create_body("x", 2)),
            ),
            ("GET", manage(&format!("/api/bots/voices/{id}/state")), None),
            (
                "PATCH",
                manage(&format!("/api/bots/voices/{id}")),
                Some(json!({"name": "x"})),
            ),
            ("DELETE", manage(&format!("/api/bots/voices/{id}")), None),
        ] {
            let (status, _) = call(&app, method, &uri, Some(user), body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{user} {method} {uri}");
        }
    }
    // 管理者はできる。
    let (status, body) = call(&app, "GET", &manage("/api/bots/voices"), Some(ADMIN), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_of(&body)[0]["name"], "alice");

    let (status, _) = call(&app, "GET", "/api/bots/voices", Some(ALICE), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        "GET",
        "/api/bots/voices?botId=nope",
        Some(ALICE),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn one_active_voice_per_bot_is_served_to_people_who_can_use_the_bot() {
    let (db, path) = fresh_db();
    seed(&path);
    let app = app(db.db());
    let client = format!("/api/client/voice?botId={BOT}");
    let client_state = format!("/api/client/voice/state?botId={BOT}");

    // 選ばれていなければ null（state は 404）。
    let first = create(&app, "first", false).await;
    let (status, body) = call(&app, "GET", &client, Some(BOB), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_of(&body), Value::Null);
    let (status, _) = call(&app, "GET", &client_state, Some(BOB), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 作成と同時に選ぶ → 次に選んだ声だけが active。
    create(&app, "second", true).await;
    let (status, body) = call(
        &app,
        "PATCH",
        &manage(&format!("/api/bots/voices/{first}")),
        Some(ALICE),
        Some(json!({"active": true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json_of(&body)["active"], true);
    let (_, body) = call(&app, "GET", &manage("/api/bots/voices"), Some(ALICE), None).await;
    let list = json_of(&body);
    let active: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["active"] == true)
        .map(|v| v["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(active, vec![first.clone()]);

    // 作成者も共有相手も選択中の声を読める。
    for user in [ALICE, BOB] {
        let (status, body) = call(&app, "GET", &client, Some(user), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json_of(&body)["id"], first.as_str());
        let (status, bytes) = call(&app, "GET", &client_state, Some(user), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(bytes, state_bytes(2));
    }
    // Bot を使えない人は読めない。botId 無しは 403。
    let (status, _) = call(&app, "GET", &client, Some(EVE), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, "GET", "/api/client/voice", Some(ALICE), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 選択を外すと既定の声（null）に戻る。
    let (status, _) = call(
        &app,
        "PATCH",
        &manage(&format!("/api/bots/voices/{first}")),
        Some(ALICE),
        Some(json!({"active": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, body) = call(&app, "GET", &client, Some(ALICE), None).await;
    assert_eq!(json_of(&body), Value::Null);
}

#[tokio::test]
async fn rejects_invalid_input() {
    let (db, path) = fresh_db();
    seed(&path);
    let app = app(db.db());
    let mut wrong_size = create_body("x", 2);
    wrong_size["mask"] = json!([true, true, true]);
    let mut empty_name = create_body("x", 2);
    empty_name["name"] = json!("   ");
    let mut bad_source = create_body("x", 2);
    bad_source["source"] = json!("upload");
    for body in [wrong_size, empty_name, bad_source] {
        let (status, _) = call(
            &app,
            "POST",
            &manage("/api/bots/voices"),
            Some(ALICE),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn limits_the_number_of_voices() {
    let (db, path) = fresh_db();
    seed(&path);
    let app = app(db.db());
    for i in 0..MAX_VOICES_PER_BOT {
        create(&app, &format!("v{i}"), false).await;
    }
    let (status, _) = call(
        &app,
        "POST",
        &manage("/api/bots/voices"),
        Some(ALICE),
        Some(create_body("over", 1)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn deleting_the_bot_deletes_its_voices() {
    let (db, path) = fresh_db();
    seed(&path);
    let app = app(db.db());
    create(&app, "alice", true).await;
    let conn = rusqlite::Connection::open(&path).expect("open");
    conn.execute_batch("PRAGMA foreign_keys = ON; DELETE FROM bots WHERE id = 'bot_alice';")
        .expect("delete bot");
    let count: i64 = conn
        .query_row("SELECT COUNT(*) FROM bot_voices", [], |r| r.get(0))
        .expect("count");
    assert_eq!(count, 0);
}
