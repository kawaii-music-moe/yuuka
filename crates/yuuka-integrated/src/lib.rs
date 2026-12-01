//! yuuka-integrated — Bot 統合管理 API（`/api/integrated/*`・全ルート auth:"user"）。Node
//! `integratedRoutes.ts` パリティ。owner が「自分の Bot」のヘルス/起動停止と「自分のリソース
//! （認証情報/MCP/Google）」の Bot 別利用許可を一括管理する。全アクセスは auth:"user" かつ owner
//! 本人スコープ（[`AuthenticatedUser`](yuuka_web::AuthenticatedUser) extractor で型強制）。
//!
//! DB 効果は [`repo`] の直接 SQL（yuuka-orchestrator 非依存）と yuuka-google の repo 再利用で常に完全に
//! 働く。ルート固有の実行時依存（Bot ライフサイクル・Google Calendar 取得）は [`IntegratedRuntime`] に
//! まとめ `Extension` レイヤで注入する（`SettingsRuntime`/`AdminRuntime` と同方式）。
//!
//! **Bot ライフサイクルシーム**（[`BotLifecycle`]）: `run_status`（Node `botRunStatus`）・`start`（Node
//! `startCustomBot`）・`stop`（Node `stopCustomBot`）は稼働中 Discord クライアントに触れる。Discord
//! gateway は `YUUKA_RUST_DISCORD` ゲート既定 off のため既定は [`NullBotLifecycle`] に縮退する
//! （`run_status`→`{false,false}`・`start`→`false`・`stop`→no-op）。この縮退は正直である：gateway 無しでは
//! Discord Bot が本当に起動できないため、start/restart は `set_bot_stopped(false)` を DB へ反映してから
//! `start`→`false` → **502**（running:false, connected:false）を返す。**DB 効果（stopped フラグ・許可付与・
//! Google 割当・floor 進行）は常に完全に働く**。gateway 配線後に実 `BotLifecycle` を注入すれば live 化する。
//!
//! Google Calendar 取得は [`yuuka_google::CalendarPort`] シーム越し（未配線時は
//! [`NullCalendar`](yuuka_google::NullCalendar)＝空一覧・キャッシュ無効化 no-op）。

use std::sync::Arc;

use async_trait::async_trait;
use axum::routing::{get, post};
use axum::{Extension, Router};
use yuuka_google::CalendarPort;
use yuuka_web::AppState;

pub mod repo;
mod routes;

/// Bot のランタイム稼働状態（Node `botRunStatus` の戻り `{running, connected}`）。
#[derive(Debug, Clone, Copy)]
pub struct BotRunStatus {
    /// クライアントが生成済みか（Node `!!client.readyAt` / `!!customClients.get(botId)`）。
    pub running: bool,
    /// Discord gateway と接続済みか（Node `client.isReady()` / `!!c?.readyAt`）。
    pub connected: bool,
}

/// 稼働中 Discord クライアントへの起動/停止/状態照会ポート（Node `startCustomBot`/`stopCustomBot`/
/// `botRunStatus`）。gateway 未配線時は [`NullBotLifecycle`] へ縮退する。
#[async_trait]
pub trait BotLifecycle: Send + Sync {
    /// Bot の稼働状態を返す（Node `botRunStatus`）。
    fn run_status(&self, bot_id: &str) -> BotRunStatus;
    /// 保存済みトークンで Bot を（再）起動する（Node `startCustomBot`・成否 bool）。
    async fn start(&self, bot_id: &str) -> bool;
    /// 稼働中の Bot クライアントを停止する（Node `stopCustomBot`）。冪等・未稼働は no-op。
    async fn stop(&self, bot_id: &str);
}

/// Discord gateway 未配線時の縮退実装（正直な縮退：起動不能・非稼働）。
pub struct NullBotLifecycle;

#[async_trait]
impl BotLifecycle for NullBotLifecycle {
    fn run_status(&self, _bot_id: &str) -> BotRunStatus {
        BotRunStatus {
            running: false,
            connected: false,
        }
    }
    async fn start(&self, _bot_id: &str) -> bool {
        false
    }
    async fn stop(&self, _bot_id: &str) {}
}

/// 統合ルートが使う実行時依存（`Extension` で各ハンドラへ注入）。
pub struct IntegratedRuntime {
    /// Bot 起動/停止/状態照会のシーム（未配線時は [`NullBotLifecycle`]）。
    lifecycle: Arc<dyn BotLifecycle>,
    /// Google Calendar 取得/キャッシュ無効化のシーム（未配線時は
    /// [`NullCalendar`](yuuka_google::NullCalendar)）。
    calendar: Arc<dyn CalendarPort>,
}

impl IntegratedRuntime {
    /// 実行時依存を束ねる。
    #[must_use]
    pub fn new(lifecycle: Arc<dyn BotLifecycle>, calendar: Arc<dyn CalendarPort>) -> Self {
        Self {
            lifecycle,
            calendar,
        }
    }
}

/// 統合ルータ（`AppState` 上でマージされる）。ルート固有依存を `Extension` で載せる。
pub fn routes(runtime: Arc<IntegratedRuntime>) -> Router<AppState> {
    Router::new()
        .route("/api/integrated/overview", get(routes::overview))
        .route("/api/integrated/bots/start", post(routes::bots_start))
        .route("/api/integrated/bots/stop", post(routes::bots_stop))
        .route("/api/integrated/bots/restart", post(routes::bots_restart))
        .route(
            "/api/integrated/bots/clear-history",
            post(routes::bots_clear_history),
        )
        .route("/api/integrated/grants/mcp", post(routes::grants_mcp))
        .route("/api/integrated/bots/mcp", get(routes::mcp_grants))
        .route(
            "/api/integrated/grants/credential",
            post(routes::grants_credential),
        )
        .route("/api/integrated/grants/google", post(routes::grants_google))
        .route(
            "/api/integrated/google/accounts/primary",
            post(routes::google_accounts_primary),
        )
        .route(
            "/api/integrated/google/accounts/delete",
            post(routes::google_accounts_delete),
        )
        .route(
            "/api/integrated/google/accounts/calendars",
            post(routes::google_accounts_calendars),
        )
        .route(
            "/api/integrated/google/accounts/{id}/calendars",
            get(routes::google_account_calendars_list),
        )
        .layer(Extension(runtime))
}

#[cfg(test)]
mod tests {

    use std::sync::Arc;
    use yuuka_test_support::{
        user as test_user, FakeAuth, TestApp, TestDb, TestResponse, GOOD_TOKEN,
    };

    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use rusqlite::{params, Connection};
    use serde_json::Value;

    use yuuka_google::NullCalendar;

    use yuuka_web::{AppState, WebConfig};

    use crate::{IntegratedRuntime, NullBotLifecycle};

    fn fresh_db() -> (TestDb, std::path::PathBuf) {
        let db = TestDb::migrated();
        let path = db.path().to_path_buf();
        (db, path)
    }

    fn app_for(db: TestDb, user: &str) -> TestApp {
        let auth = FakeAuth::none()
            .session(GOOD_TOKEN, test_user(user))
            .into_backend();
        let state = AppState::new(auth, WebConfig::default(), db.db());
        let rt = Arc::new(IntegratedRuntime::new(
            Arc::new(NullBotLifecycle),
            Arc::new(NullCalendar),
        ));
        TestApp::from_router(super::routes(rt).with_state(state)).keep_db(db)
    }

    fn seed_user(path: &std::path::Path, user: &str) {
        Connection::open(path)
            .expect("open")
            .execute(
                "INSERT OR IGNORE INTO users (id, username, salt) \
                 VALUES (?1, ?1, 's')",
                params![user],
            )
            .expect("seed user");
    }

    fn seed_bot(path: &std::path::Path, bot: &str, user: &str, token: Option<&str>) {
        Connection::open(path)
            .expect("open")
            .execute(
                "INSERT INTO bots (id, user_id, name, discord_token_encrypted) \
                 VALUES (?1, ?2, ?1, ?3)",
                params![bot, user, token],
            )
            .expect("seed bot");
    }

    async fn body_json(resp: TestResponse) -> Value {
        resp.json()
    }

    #[tokio::test]
    async fn overview_lists_owned_bots_without_system_default() {
        let (db, path) = fresh_db();
        seed_user(&path, "owner");
        // owner がシステム Bot の持ち主（トークンを設定した管理者）でも一覧には出さない（issue #143）。
        seed_bot(&path, "system_default", "owner", Some("ENC"));
        seed_bot(&path, "b1", "owner", Some("ENC"));
        let app = app_for(db, "owner");

        let resp = app.get("/api/integrated/overview").await;
        assert_eq!(resp.status, StatusCode::OK);
        let j = body_json(resp).await;
        assert_eq!(j["success"], Value::Bool(true));
        let bots = j["bots"].as_array().unwrap();
        // 所有 b1 のみ。
        assert_eq!(bots.len(), 1);
        assert_eq!(bots[0]["id"], "b1");
        assert!(bots[0].get("is_system_default").is_none());
        // Null シーム → running/connected は false。
        assert_eq!(bots[0]["running"], Value::Bool(false));
        assert_eq!(bots[0]["connected"], Value::Bool(false));
        // b1 は has_token:true、preset は既定 capabilities（secretary）。
        assert_eq!(bots[0]["has_token"], Value::Bool(true));
        assert_eq!(bots[0]["preset"], "secretary");
        assert_eq!(bots[0]["google_setting"], "primary");
    }

    #[tokio::test]
    async fn start_forbidden_for_system_default() {
        let (db, path) = fresh_db();
        seed_user(&path, "owner");
        seed_user(&path, "admin");
        seed_bot(&path, "system_default", "admin", None);
        let app = app_for(db, "owner");

        let resp = app
            .post("/api/integrated/bots/start")
            .json("{\"botId\":\"system_default\"}")
            .await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN);
        let j = body_json(resp).await;
        assert_eq!(j["message"], "このBotを操作する権限がありません。");
    }

    #[tokio::test]
    async fn start_degraded_502_but_clears_stopped() {
        let (db, path) = fresh_db();
        seed_user(&path, "owner");
        seed_bot(&path, "b1", "owner", Some("ENC"));
        // 事前に stopped=1 にしておく（DB 効果で解除されることを確認）。
        Connection::open(&path)
            .unwrap()
            .execute("UPDATE bots SET stopped = 1 WHERE id = 'b1'", [])
            .unwrap();
        let app = app_for(db, "owner");

        let resp = app
            .post("/api/integrated/bots/start")
            .json("{\"botId\":\"b1\"}")
            .await;
        // Null シーム start→false ⇒ 502・running/connected false（正直な縮退）。
        assert_eq!(resp.status, StatusCode::BAD_GATEWAY);
        let j = body_json(resp).await;
        assert_eq!(j["success"], Value::Bool(false));
        assert_eq!(
            j["message"],
            "起動に失敗しました（トークンを確認してください）。"
        );
        assert_eq!(j["running"], Value::Bool(false));
        // DB 効果は完全に働く: stopped は 0 に解除されている。
        let stopped: i64 = Connection::open(&path)
            .unwrap()
            .query_row("SELECT stopped FROM bots WHERE id = 'b1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stopped, 0);
    }

    #[tokio::test]
    async fn stop_persists_stopped_flag() {
        let (db, path) = fresh_db();
        seed_user(&path, "owner");
        seed_bot(&path, "b1", "owner", Some("ENC"));
        let app = app_for(db, "owner");

        let resp = app
            .post("/api/integrated/bots/stop")
            .json("{\"botId\":\"b1\"}")
            .await;
        assert_eq!(resp.status, StatusCode::OK);
        let j = body_json(resp).await;
        assert_eq!(j["message"], "停止しました。");
        let stopped: i64 = Connection::open(&path)
            .unwrap()
            .query_row("SELECT stopped FROM bots WHERE id = 'b1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(stopped, 1);
    }

    #[tokio::test]
    async fn clear_history_and_grant_credential_404() {
        let (db, path) = fresh_db();
        seed_user(&path, "owner");
        seed_bot(&path, "b1", "owner", Some("ENC"));
        Connection::open(&path)
            .unwrap()
            .execute(
                "INSERT INTO message_logs (user_id, bot_id, role, content) \
                 VALUES ('owner','b1','user','hi')",
                [],
            )
            .unwrap();
        let app = app_for(db, "owner");

        // clear-history 200。
        let resp = app
            .post("/api/integrated/bots/clear-history")
            .json("{\"botId\":\"b1\"}")
            .await;
        assert_eq!(resp.status, StatusCode::OK);
        let j = body_json(resp).await;
        assert_eq!(
            j["message"],
            "会話履歴をクリアしました（次のメッセージから新しい会話になります。永続ログは保持されます）。"
        );

        // 秘書 floor が書かれている（b1 は既定 capabilities=secretary → 秘書キー）。
        let floor: Option<String> = Connection::open(&path)
            .unwrap()
            .query_row(
                "SELECT value FROM system_settings WHERE key = 'context_floor:b1:owner'",
                [],
                |r| r.get(0),
            )
            .ok();
        assert!(floor.is_some());

        // grants/credential: 存在しない service → 404。
        let resp = app
            .post("/api/integrated/grants/credential")
            .json("{\"botId\":\"b1\",\"serviceName\":\"ghost\",\"granted\":true}")
            .await;
        assert_eq!(resp.status, StatusCode::NOT_FOUND);
        let j = body_json(resp).await;
        assert_eq!(j["message"], "対象の認証情報が見つかりません。");
    }

    /// issue #143: システム Bot へは持ち主（管理者）でも MCP・認証情報を許可できず、
    /// 許可のための bots 行の自動作成もしない。
    #[tokio::test]
    async fn grants_reject_system_default_and_do_not_seed_it() {
        let (db, path) = fresh_db();
        seed_user(&path, "owner");
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "INSERT INTO mcp_servers (id, user_id, name, endpoint_url) \
             VALUES (7, 'owner', 'srv', 'https://ex.test')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO credentials (user_id, service_name, username, encrypted_password, iv, auth_tag) \
             VALUES ('owner', 'github', 'me', 'e', 'i', 't')",
            [],
        )
        .unwrap();
        let app = app_for(db, "owner");
        let post = |uri: &'static str, body: &'static str| {
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("cookie", "__Host-yuuka-session=good")
                .header("content-type", "application/json")
                .body(Body::from(body))
                .unwrap()
        };

        let resp = app
            .oneshot(post(
                "/api/integrated/grants/mcp",
                "{\"botId\":\"system_default\",\"serverId\":7,\"granted\":true}",
            ))
            .await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN);
        let resp = app
            .oneshot(post(
                "/api/integrated/grants/credential",
                "{\"botId\":\"system_default\",\"serviceName\":\"github\",\"granted\":true}",
            ))
            .await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN);
        let resp = app
            .get("/api/integrated/bots/mcp?botId=system_default")
            .await;
        assert_eq!(resp.status, StatusCode::FORBIDDEN);

        // 操作したユーザーを持ち主にした system_default 行が作られていない。
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM bots WHERE id = 'system_default'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 0);
    }
}
