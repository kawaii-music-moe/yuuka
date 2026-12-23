//! Bot インスタンス管理 Web-API（Node `botRoutes` の CRUD 部分・全て auth:user）。
//!
//! 一覧 / 作成 / 削除 / プロフィール編集。共有 3 本は [`crate::share_routes`]、sync-discord（Discord live
//! 依存）は後続。応答の Bot ビューは Node `botViewSchema` のホワイトリストに一致させ、暗号文トークン等の
//! 機密列は構造的に出さない（`has_token`/`has_gemini_key` の有無と稼働状態のみ）。
//!
//! **ランタイムのシーム**: 稼働状態（running/connected/shared）と削除時の停止は [`BotViewRuntime`] ポート
//! 越しに扱う。Discord 未配線時は既定 [`NullBotViewRuntime`]（非稼働・停止 no-op）へ縮退する。
//! `discord_application_id` はトークン復号（[`SystemCrypto::decrypt_text`]）→先頭 base64url セグメントで
//! 導出する（crypto 未注入・復号失敗時は同期済み値のみ／なければ null）。

use std::sync::Arc;

use axum::extract::{Extension, Query, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::{json, Value};
use yuuka_core::{CapabilitySet, DbError};
use yuuka_crypto::SystemCrypto;
use yuuka_web::error::{bad_request, forbidden, not_found, server_error, status_json};
use yuuka_web::response::{json_ok, outcome_message};
use yuuka_web::{has_bot_access, AppState, AuthenticatedUser, Db};

use crate::bot_repo::{self, BotDetail};
use crate::discord_live::{DiscordLive, NullDiscordLive};
use crate::preset::{self, BotPresetId};
use crate::route_util::str_field;

/// Bot ランタイムのシーム（稼働状態の問い合わせ + カスタム Bot の停止・Node の `client`/`customClients`）。
pub trait BotViewRuntime: Send + Sync {
    /// 共有デフォルト Bot が接続済みか（`client.isReady()`）。
    fn default_ready(&self) -> bool;
    /// 指定 Bot の専用クライアントが起動しているか（`customClients.has(id)`）。
    fn custom_running(&self, bot_id: &str) -> bool;
    /// 指定 Bot の専用クライアントが接続済みか（`client.isReady()`）。
    fn custom_ready(&self, bot_id: &str) -> bool;
    /// 専用クライアントを停止する（削除時・`stopCustomBot`）。
    fn stop_custom(&self, bot_id: &str);
}

/// Discord 未配線時の既定ランタイム（非稼働・停止 no-op）。
pub struct NullBotViewRuntime;

impl BotViewRuntime for NullBotViewRuntime {
    fn default_ready(&self) -> bool {
        false
    }
    fn custom_running(&self, _bot_id: &str) -> bool {
        false
    }
    fn custom_ready(&self, _bot_id: &str) -> bool {
        false
    }
    fn stop_custom(&self, _bot_id: &str) {}
}

/// app-id 導出用の crypto（省略可・Extension で運ぶための newtype）。
#[derive(Clone)]
struct ViewCrypto(Option<Arc<SystemCrypto>>);

/// Bot 管理ルータ（既定 [`NullBotViewRuntime`]・crypto なし・Discord ライブ照会は Null 縮退）。
pub fn routes() -> Router<AppState> {
    routes_with(
        Arc::new(NullBotViewRuntime),
        None,
        Arc::new(NullDiscordLive),
    )
}

/// ランタイム/crypto/Discord ライブ照会を注入して Bot 管理ルータを組む（Discord/crypto 配線時に使う）。
pub fn routes_with(
    runtime: Arc<dyn BotViewRuntime>,
    crypto: Option<Arc<SystemCrypto>>,
    live: Arc<dyn DiscordLive>,
) -> Router<AppState> {
    Router::new()
        .route(
            "/api/bots",
            get(list_bots).post(create_bot).delete(delete_bot),
        )
        .route("/api/bots/profile", post(update_profile))
        .route("/api/bots/sync-discord", post(sync_discord))
        .layer(Extension(runtime))
        .layer(Extension(ViewCrypto(crypto)))
        // sync-discord の Discord ライブ照会シーム（gateway 未配線時は Null＝Bot ユーザー無し）。
        .layer(Extension(live))
}

// ─── GET /api/bots ───────────────────────────────────────────────────────────

/// `GET /api/bots` の query。
#[derive(Deserialize)]
struct ListBotsQuery {
    /// 指定すると、一覧のうちその Bot だけを返す（見えない Bot なら空）。
    #[serde(default, rename = "botId")]
    bot_id: Option<String>,
}

async fn list_bots(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(q): Query<ListBotsQuery>,
    Extension(rt): Extension<Arc<dyn BotViewRuntime>>,
    Extension(ViewCrypto(crypto)): Extension<ViewCrypto>,
) -> Response {
    let bots = match bot_repo::list_bots_for_user(&db, &user.0.user_id).await {
        Ok(b) => b,
        Err(_) => return server_error(),
    };
    let (sec_name, mcp_name) = match preset_display_names(&db).await {
        Ok(v) => v,
        Err(_) => return server_error(),
    };
    let views: Vec<Value> = bots
        .iter()
        .filter(|b| q.bot_id.as_deref().is_none_or(|id| id == b.id))
        .map(|b| bot_view(b, rt.as_ref(), crypto.as_deref(), &sec_name, &mcp_name))
        .collect();
    json_ok(json!({ "success": true, "bots": views }))
}

// ─── POST /api/bots（作成） ──────────────────────────────────────────────────

async fn create_bot(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Extension(rt): Extension<Arc<dyn BotViewRuntime>>,
    Extension(ViewCrypto(crypto)): Extension<ViewCrypto>,
    Json(body): Json<Value>,
) -> Response {
    let uid = user.0.user_id;
    let name = str_field(&body, "name");
    if name.is_empty() {
        return bad_request("Botの名前は必須です。");
    }
    // プリセット（未指定は secretary・未知は 400）。
    let preset_input = body
        .get("preset")
        .and_then(Value::as_str)
        .unwrap_or("secretary");
    let Some(preset) = BotPresetId::from_id(preset_input) else {
        return bad_request("不明なプリセットです。");
    };
    // 汎用モードは新しく選べない（既存の汎用モード Bot はそのまま動く）。
    if preset == BotPresetId::McpAssistant {
        return bad_request("汎用モードは選べません。");
    }

    let bot_id = new_bot_id();
    match bot_repo::create_bot(&db, &bot_id, &uid, &name).await {
        Ok(_) => {}
        Err(DbError::LimitReached(message)) => return bad_request(&message),
        Err(_) => return server_error(),
    }
    // 作成後の最新行でビューを組む（既定 capabilities＝秘書）。
    let created = match bot_repo::get_bot_detail(&db, &bot_id).await {
        Ok(Some(b)) => b,
        Ok(None) => return server_error(),
        Err(_) => return server_error(),
    };
    let (sec_name, mcp_name) = match preset_display_names(&db).await {
        Ok(v) => v,
        Err(_) => return server_error(),
    };
    let message = "Botを作成しました。";
    json_ok(json!({
        "success": true,
        "bot": bot_view(&created, rt.as_ref(), crypto.as_deref(), &sec_name, &mcp_name),
        "message": message,
    }))
}

// ─── DELETE /api/bots ────────────────────────────────────────────────────────

/// `DELETE /api/bots` の query（管理画面は `?botId=` で送り、body は付けない）。
#[derive(Deserialize)]
struct DeleteBotQuery {
    #[serde(default, rename = "botId")]
    bot_id: Option<String>,
}

async fn delete_bot(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Extension(rt): Extension<Arc<dyn BotViewRuntime>>,
    Query(q): Query<DeleteBotQuery>,
    body: Option<Json<Value>>,
) -> Response {
    let uid = user.0.user_id;
    // botId は body 優先・無ければ query（Content-Type 無しの DELETE を 415 にしない）。
    let bot_id = body
        .map(|Json(b)| str_field(&b, "botId"))
        .filter(|id| !id.is_empty())
        .or_else(|| q.bot_id.map(|id| id.trim().to_owned()))
        .unwrap_or_default();
    if bot_id.is_empty() {
        return bad_request("Bot IDが必要です。");
    }
    if bot_id.starts_with("bot_default_") || bot_id == "system_default" {
        return bad_request("デフォルトのBotは削除できません。");
    }
    let bot = match bot_repo::get_bot_detail(&db, &bot_id).await {
        Ok(b) => b,
        Err(_) => return server_error(),
    };
    // Node: `!bot || bot.user_id !== uid` は 403（不在も所有外もまとめて 403）。
    let is_owner = bot.is_some_and(|b| b.user_id == uid);
    if !is_owner {
        return forbidden("Botの所有者のみが削除できます。");
    }
    // 稼働中の専用クライアントを停止（シーム・no-op 縮退）。
    rt.stop_custom(&bot_id);
    let ok = match bot_repo::delete_bot(&db, &bot_id).await {
        Ok(v) => v,
        Err(_) => return server_error(),
    };
    outcome_message(ok, "Botを削除しました。")
}

// ─── POST /api/bots/profile ──────────────────────────────────────────────────

async fn update_profile(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Extension(live): Extension<Arc<dyn DiscordLive>>,
    Json(body): Json<Value>,
) -> Response {
    let uid = user.0.user_id;
    let bot_id = str_field(&body, "botId");
    if bot_id.is_empty() {
        return bad_request("botId が必要です。");
    }
    if bot_id == "system_default" {
        return forbidden("デフォルトBotのプロフィールは変更できません。");
    }
    let bot = match bot_repo::get_bot_detail(&db, &bot_id).await {
        Ok(b) => b,
        Err(_) => return server_error(),
    };
    let Some(bot) = bot.filter(|b| b.user_id == uid) else {
        return forbidden("Botの所有者のみが変更できます。");
    };
    let linked = match body.get("nameLinkedToDiscord") {
        None => None,
        Some(Value::Bool(value)) => Some(*value),
        Some(_) => return bad_request("nameLinkedToDiscord は真偽値で指定してください。"),
    };
    if linked.is_some() && body.get("name").is_some() {
        return bad_request("同期の切り替えと名前の保存は別々に行ってください。");
    }
    let name = if linked.is_some() {
        bot.name.clone()
    } else {
        str_field(&body, "name")
    };
    if linked.is_none() && (name.is_empty() || name.chars().count() > 50) {
        return bad_request("Botの名前は1〜50文字で入力してください。");
    }
    let avatar = str_field(&body, "avatarUrl");
    let avatar_opt = (!avatar.is_empty()).then_some(avatar.as_str());
    let effective_linked = linked.unwrap_or(bot.name_linked_to_discord);
    let saved_name = if effective_linked {
        // ON への切り替えは現在の Discord 名。ON 中の保存は Discord を先に更新。
        let account = if linked == Some(true) {
            live.fetch_bot_account(&bot_id).await
        } else {
            live.rename_bot_account(&bot_id, &name).await
        };
        let account = match account {
            Ok(account) if !account.username.trim().is_empty() => account,
            Ok(_) => return bad_request("DiscordのBotアカウント名を取得できませんでした。"),
            Err(message) => return bad_request(&message),
        };
        if let Err(error) = bot_repo::save_discord_account_name(
            &db,
            &bot_id,
            &account.username,
            &account.id,
            avatar_opt,
        )
        .await
        {
            tracing::error!(%error, %bot_id, "Discord アカウント名の保存に失敗");
            return server_error();
        }
        account.username
    } else {
        // OFF は Discord の稼働状態に依存しない。同期解除だけなら保存済み名を保持する。
        if bot_repo::update_bot_profile(&db, &bot_id, &name, avatar_opt, linked)
            .await
            .is_err()
        {
            return server_error();
        }
        name
    };
    json_ok(
        json!({ "success": true, "name": saved_name, "name_linked_to_discord": effective_linked, "message": "Botのプロフィールを更新しました。" }),
    )
}

// ─── POST /api/bots/sync-discord（Discord プロフィール同期・Discord live 依存） ──

async fn sync_discord(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Extension(live): Extension<Arc<dyn DiscordLive>>,
    Json(body): Json<Value>,
) -> Response {
    let uid = user.0.user_id;
    let bot_id = str_field(&body, "botId");
    if bot_id.is_empty() {
        return bad_request("botId が必要です。");
    }
    // 共有可のアクセス権（オーナー限定ではない・Node `hasBotAccess`）。
    match has_bot_access(&db, &uid, &bot_id).await {
        Ok(true) => {}
        Ok(false) => return forbidden("アクセス権限がありません。"),
        Err(_) => return server_error(),
    }
    // Bot の実在確認。
    match bot_repo::get_bot(&db, &bot_id).await {
        Ok(Some(_)) => {}
        Ok(None) => return not_found("Bot が見つかりません。"),
        Err(_) => return server_error(),
    }
    // トークン設定有無（起動していないがトークンはある → 400 誘導）。
    let has_token = match bot_repo::bot_discord_token(&db, &bot_id).await {
        Ok(t) => t.is_some(),
        Err(_) => return server_error(),
    };

    // Node: customClients → (token あり&未起動=400) → defaultBotClient → 無ければ 503。
    let bot_user = if let Some(u) = live.custom_bot_user(&bot_id).await {
        Some(u)
    } else if has_token {
        return bad_request("Botクライアントが起動していません。先にBotを起動してください。");
    } else {
        live.default_bot_user().await
    };
    let Some(bot_user) = bot_user else {
        return status_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "Discordクライアントが準備できていません。サーバーを確認してください。",
        );
    };

    if let Err(_e) = bot_repo::update_discord_profile(
        &db,
        &bot_id,
        &bot_user.username,
        &bot_user.avatar_url,
        &bot_user.id,
    )
    .await
    {
        return server_error();
    }
    json_ok(json!({
        "success": true,
        "discord_username": bot_user.username,
        "discord_avatar_url": bot_user.avatar_url,
        "discord_application_id": bot_user.id,
        "message": format!("Discordプロフィールを同期しました: {}", bot_user.username),
    }))
}

// ─── ビュー構築 ──────────────────────────────────────────────────────────────

/// Bot ビュー（Node `toBotView`＝`botViewSchema` ホワイトリスト）。機密列は出さない。
fn bot_view(
    bot: &BotDetail,
    rt: &dyn BotViewRuntime,
    crypto: Option<&SystemCrypto>,
    sec_name: &str,
    mcp_name: &str,
) -> Value {
    let caps = bot_repo::parse_capabilities(&bot.capabilities);
    let preset = preset::preset_id_for_capabilities(&caps);
    let (running, connected, shared) = bot_health(rt, bot, &caps);
    let display = match preset {
        BotPresetId::Secretary => sec_name,
        BotPresetId::McpAssistant => mcp_name,
    };
    json!({
        "id": bot.id,
        "user_id": bot.user_id,
        "name": bot.name,
        "name_linked_to_discord": bot.name_linked_to_discord,
        "recommended_persona_id": bot.recommended_persona_id,
        "persona_id": bot.persona_id,
        "capabilities": bot.capabilities,
        "discord_username": bot.discord_username,
        "discord_avatar_url": bot.discord_avatar_url,
        "discord_application_id": resolve_app_id(bot, crypto),
        "suspended": i64::from(bot.suspended),
        "created_at": bot.created_at,
        "updated_at": bot.updated_at,
        "preset": preset.as_str(),
        "preset_display_name": display,
        "has_gemini_key": bot.has_gemini_key,
        "has_token": bot.has_token,
        "running": running,
        "connected": connected,
        "shared": shared,
    })
}

/// 稼働状態を判定する（Node `botHealth`・running/connected/shared）。
fn bot_health(
    rt: &dyn BotViewRuntime,
    bot: &BotDetail,
    caps: &CapabilitySet,
) -> (bool, bool, bool) {
    if bot.suspended {
        return (false, false, false);
    }
    if bot.id == "system_default" {
        let up = rt.default_ready();
        return (up, up, false);
    }
    if bot.has_token {
        let running = rt.custom_running(&bot.id);
        let connected = running && rt.custom_ready(&bot.id);
        return (running, connected, false);
    }
    // トークン未設定の汎用モード（secretary 無し）は専用接続必須のため停止扱い。
    if !caps.has("secretary") {
        return (false, false, false);
    }
    // トークン未設定の秘書系はデフォルト接続にフォールバック（shared 表示）。
    let up = rt.default_ready();
    (up, up, true)
}

/// application/client ID を解決する（Node `resolveBotApplicationId`）。
/// 同期済み `discord_application_id` を優先し、無ければ保存トークンを復号して先頭 base64url
/// セグメント（=app id）を導く。復号失敗・crypto 未注入・不正形式は `None`（招待カードは未取得表示）。
fn resolve_app_id(bot: &BotDetail, crypto: Option<&SystemCrypto>) -> Option<String> {
    if let Some(id) = bot.discord_application_id.as_deref() {
        if !id.is_empty() {
            return Some(id.to_owned());
        }
    }
    let enc = bot.token_enc.as_ref()?;
    let token = crypto?
        .decrypt_text(&enc.encrypted, &enc.iv, &enc.tag)
        .ok()?;
    let first = token.split('.').next()?;
    let decoded = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(first)
        .ok()?;
    let s = std::str::from_utf8(&decoded).ok()?;
    // Discord snowflake（17〜20 桁の数値）のみ採用。
    if (17..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit()) {
        Some(s.to_owned())
    } else {
        None
    }
}

/// 秘書 / 汎用モードの表示名を 1 度だけ引く（一覧の各 Bot で共有）。
async fn preset_display_names(db: &Db) -> Result<(String, String), yuuka_core::DbError> {
    let sec = preset::preset_display_name(db, BotPresetId::Secretary).await?;
    let mcp = preset::preset_display_name(db, BotPresetId::McpAssistant).await?;
    Ok((sec, mcp))
}

// ─── ヘルパ ──────────────────────────────────────────────────────────────────

/// `bot_<uuid v4>` を生成する（Node `bot_${crypto.randomUUID()}`）。
fn new_bot_id() -> String {
    let mut b = [0u8; 16];
    // CSPRNG 失敗は実質起こらない（起きたら固定バイトで継続＝衝突は UNIQUE 制約が拾う）。
    let _ = getrandom::getrandom(&mut b);
    yuuka_types::bot_id_from_random(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use yuuka_test_support::{send, FakeAuth, TestApp, TestDb};

    use axum::http::StatusCode;
    use secrecy::SecretString;

    fn auth() -> FakeAuth {
        FakeAuth::users(&["owner", "other"])
    }

    fn seed_db() -> TestDb {
        let db = TestDb::migrated();
        db.seed_users(&["owner", "other"]);
        db
    }

    fn app() -> TestApp {
        TestApp::with_auth(super::routes(), auth(), seed_db())
    }

    #[derive(Default)]
    struct AccountLive {
        name: std::sync::Mutex<String>,
        unavailable: std::sync::atomic::AtomicBool,
        renames: AtomicU64,
    }

    #[async_trait::async_trait]
    impl DiscordLive for AccountLive {
        async fn custom_bot_user(&self, _: &str) -> Option<crate::discord_live::DiscordBotUser> {
            None
        }
        async fn default_bot_user(&self) -> Option<crate::discord_live::DiscordBotUser> {
            None
        }
        async fn guild_options(&self, _: &str, _: &str) -> crate::discord_live::GuildOptions {
            crate::discord_live::GuildOptions::default()
        }
        async fn fetch_bot_account(
            &self,
            _: &str,
        ) -> Result<crate::discord_live::DiscordBotUser, String> {
            if self.unavailable.load(Ordering::Relaxed) {
                return Err("Discord unavailable".into());
            }
            Ok(crate::discord_live::DiscordBotUser {
                id: "discord-account".into(),
                username: self.name.lock().unwrap().clone(),
                avatar_url: String::new(),
            })
        }
        async fn rename_bot_account(
            &self,
            id: &str,
            name: &str,
        ) -> Result<crate::discord_live::DiscordBotUser, String> {
            if self.unavailable.load(Ordering::Relaxed) {
                return Err("Discord update failed".into());
            }
            *self.name.lock().unwrap() = name.to_owned();
            self.renames.fetch_add(1, Ordering::Relaxed);
            self.fetch_bot_account(id).await
        }
    }

    #[tokio::test]
    async fn account_name_sync_transitions_and_failures() {
        let db = seed_db();
        bot_repo::create_bot(&db, "sync-bot", "owner", "Local")
            .await
            .unwrap();
        let live = Arc::new(AccountLive::default());
        *live.name.lock().unwrap() = "Discord".into();
        let app = TestApp::with_auth(
            routes_with(Arc::new(NullBotViewRuntime), None, live.clone()),
            auth(),
            db.clone(),
        );
        let read = || bot_repo::get_bot_detail(&db, "sync-bot");

        // OFF 保存は Discord に依存しない。
        live.unavailable.store(true, Ordering::Relaxed);
        let (st, _) = send(
            &app,
            "POST",
            "/api/bots/profile",
            "owner",
            r#"{"botId":"sync-bot","name":"Offline local"}"#,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(live.renames.load(Ordering::Relaxed), 0);
        // 取得失敗で ON にしない（古いキャッシュの名前も使わない）。
        let enable = r#"{"botId":"sync-bot","nameLinkedToDiscord":true}"#;
        let (st, _) = send(&app, "POST", "/api/bots/profile", "owner", enable).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert!(!read().await.unwrap().unwrap().name_linked_to_discord);
        live.unavailable.store(false, Ordering::Relaxed);
        let (st, response) = send(&app, "POST", "/api/bots/profile", "owner", enable).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(response["name"], "Discord");
        assert_eq!(read().await.unwrap().unwrap().name, "Discord");

        // ON 中の保存は Discord アカウントと登録名の両方を更新。
        let rename = r#"{"botId":"sync-bot","name":"Renamed account"}"#;
        let (st, _) = send(&app, "POST", "/api/bots/profile", "owner", rename).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(*live.name.lock().unwrap(), "Renamed account");
        assert_eq!(read().await.unwrap().unwrap().name, "Renamed account");
        // Discord 側の拒否では登録名も設定も変えない。
        live.unavailable.store(true, Ordering::Relaxed);
        let (st, _) = send(
            &app,
            "POST",
            "/api/bots/profile",
            "owner",
            r#"{"botId":"sync-bot","name":"Rejected"}"#,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        let saved = read().await.unwrap().unwrap();
        assert_eq!(saved.name, "Renamed account");
        assert!(saved.name_linked_to_discord);
        // OFF は名前不要で切断中でも成功し、再接続の同期でも名前を保持。
        let (st, _) = send(
            &app,
            "POST",
            "/api/bots/profile",
            "owner",
            r#"{"botId":"sync-bot","nameLinkedToDiscord":false}"#,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        bot_repo::update_discord_profile(&db, "sync-bot", "External", "", "discord-account")
            .await
            .unwrap();
        let saved = read().await.unwrap().unwrap();
        assert_eq!(saved.name, "Renamed account");
        assert!(!saved.name_linked_to_discord);
        // 空白名・型不正・他人の操作を拒否。
        for body in [
            r#"{"botId":"sync-bot","name":"   "}"#,
            r#"{"botId":"sync-bot","nameLinkedToDiscord":"true"}"#,
        ] {
            assert_eq!(
                send(&app, "POST", "/api/bots/profile", "owner", body)
                    .await
                    .0,
                StatusCode::BAD_REQUEST
            );
        }
        assert_eq!(
            send(&app, "POST", "/api/bots/profile", "other", enable)
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn list_can_be_narrowed_to_one_visible_bot() {
        let db = seed_db();
        db.exec(
            "INSERT INTO bots (id, user_id, name) VALUES \
             ('mine', 'owner', 'A'), ('mine-2', 'owner', 'B'), ('theirs', 'other', 'C')",
        );
        let app = TestApp::with_auth(super::routes(), auth(), db);
        for (query, expected) in [
            ("", vec!["mine", "mine-2"]),
            ("?botId=mine-2", vec!["mine-2"]),
            // 他人の Bot は、ID を指定しても見えない。
            ("?botId=theirs", vec![]),
        ] {
            let res = app.get(format!("/api/bots{query}")).token("owner").await;
            assert_eq!(res.status, StatusCode::OK);
            let body = res.json();
            let mut ids: Vec<&str> = body["bots"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|b| b["id"].as_str())
                .collect();
            ids.sort_unstable();
            assert_eq!(ids, expected, "{query}");
        }
    }

    #[tokio::test]
    async fn create_list_profile_delete_flow() {
        let app = app();

        // 名前必須。
        let (st, _) = send(&app, "POST", "/api/bots", "owner", "{}").await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        // 不明プリセット。
        let (st, _) = send(
            &app,
            "POST",
            "/api/bots",
            "owner",
            r#"{"name":"X","preset":"bogus"}"#,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        // 汎用モードは新しく選べない。
        let (st, _) = send(
            &app,
            "POST",
            "/api/bots",
            "owner",
            r#"{"name":"X","preset":"mcp_assistant"}"#,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        // 秘書で作成（preset 明示）。
        let (st, j) = send(
            &app,
            "POST",
            "/api/bots",
            "owner",
            r#"{"name":"MyBot","preset":"secretary"}"#,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let bot = &j["bot"];
        assert_eq!(bot["name"], "MyBot");
        assert_eq!(bot["preset"], "secretary");
        assert_eq!(bot["preset_display_name"], "パーソナル秘書");
        assert_eq!(bot["suspended"], 0);
        assert_eq!(bot["running"], false);
        assert_eq!(bot["has_token"], false);
        assert!(bot.get("discord_token_encrypted").is_none()); // 機密は出さない。
        assert_eq!(j["message"], "Botを作成しました。");
        let bot_id = bot["id"].as_str().unwrap().to_owned();
        assert!(bot_id.starts_with("bot_"));

        // 一覧に出る（秘書 preset の bot も作って 2 件）。
        send(&app, "POST", "/api/bots", "owner", r#"{"name":"SecBot"}"#).await;
        let (st, j) = send(&app, "GET", "/api/bots", "owner", "").await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(j["bots"].as_array().unwrap().len(), 2);

        // プロフィール更新。
        let (st, _) = send(
            &app,
            "POST",
            "/api/bots/profile",
            "owner",
            &format!(r#"{{"botId":"{bot_id}","name":"Renamed"}}"#),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        // 他人は変更不可。
        let (st, _) = send(
            &app,
            "POST",
            "/api/bots/profile",
            "other",
            &format!(r#"{{"botId":"{bot_id}","name":"Hax"}}"#),
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);

        // リンク設定だけの更新と一覧への永続化。
        for linked in [true, false] {
            let body = json!({ "botId": bot_id, "nameLinkedToDiscord": linked }).to_string();
            let (st, _) = send(&app, "POST", "/api/bots/profile", "other", &body).await;
            assert_eq!(st, StatusCode::FORBIDDEN);
            let (st, _) = send(&app, "POST", "/api/bots/profile", "owner", &body).await;
            assert_eq!(
                st,
                if linked {
                    StatusCode::BAD_REQUEST
                } else {
                    StatusCode::OK
                }
            );
            let (_, list) = send(&app, "GET", "/api/bots", "owner", "").await;
            let bot = list["bots"]
                .as_array()
                .unwrap()
                .iter()
                .find(|b| b["id"] == bot_id)
                .unwrap();
            assert_eq!(bot["name_linked_to_discord"], false);
            assert_eq!(bot["name"], "Renamed");
        }
        let (st, _) = send(
            &app,
            "POST",
            "/api/bots/profile",
            "owner",
            &json!({ "botId": bot_id, "nameLinkedToDiscord": "true" }).to_string(),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);

        // 削除ガード。
        let (st, _) = send(
            &app,
            "DELETE",
            "/api/bots",
            "owner",
            r#"{"botId":"system_default"}"#,
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        // 他人は削除不可。
        let (st, _) = send(
            &app,
            "DELETE",
            "/api/bots",
            "other",
            &format!(r#"{{"botId":"{bot_id}"}}"#),
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        // 所有者削除（管理画面と同じ `?botId=`・body/Content-Type 無し）。
        let resp = app
            .delete(format!("/api/bots?botId={bot_id}"))
            .token("owner")
            .await;
        assert_eq!(resp.status, StatusCode::OK);
        let j = resp.json();
        assert_eq!(j["success"], true);
        // 一覧は 1 件に。
        let (_st, j) = send(&app, "GET", "/api/bots", "owner", "").await;
        assert_eq!(j["bots"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn app_id_prefers_synced_then_derives_from_token() {
        let crypto = SystemCrypto::new(SecretString::from("test-secret-xyz")).unwrap();
        // トークン先頭セグメント = base64url("123456789012345678")（18 桁 snowflake）。
        let app_id = "123456789012345678";
        let seg = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(app_id.as_bytes());
        let token = format!("{seg}.abc.def");
        let enc = crypto.encrypt_text(&token).unwrap();

        let mut bot = BotDetail {
            id: "b1".to_owned(),
            user_id: "owner".to_owned(),
            name: "B".to_owned(),
            name_linked_to_discord: false,
            recommended_persona_id: None,
            persona_id: None,
            capabilities: r#"["persona","memory","mcp","secretary"]"#.to_owned(),
            discord_username: None,
            discord_avatar_url: None,
            discord_application_id: None,
            suspended: false,
            created_at: String::new(),
            updated_at: String::new(),
            has_token: true,
            has_gemini_key: false,
            token_enc: Some(bot_repo::EncryptedTriplet {
                encrypted: enc.encrypted,
                iv: enc.iv,
                tag: enc.auth_tag,
            }),
        };
        // 同期済み値があればそれを優先。
        bot.discord_application_id = Some("999888777666555444".to_owned());
        assert_eq!(
            resolve_app_id(&bot, Some(&crypto)).as_deref(),
            Some("999888777666555444")
        );
        // 無ければトークンから導出。
        bot.discord_application_id = None;
        assert_eq!(resolve_app_id(&bot, Some(&crypto)).as_deref(), Some(app_id));
        // crypto 未注入なら None。
        assert_eq!(resolve_app_id(&bot, None), None);
    }

    /// 上限は利用者ごと（管理者も同じ）。`system_default` は数えない。
    #[tokio::test]
    async fn create_is_refused_at_the_bot_limit() {
        let db = seed_db().with_limits(yuuka_core::Limits {
            bots: Some(1),
            ..Default::default()
        });
        db.seed_admin("boss");
        db.exec("INSERT INTO bots (id, user_id, name) VALUES ('system_default', 'boss', 's');");
        let auth = FakeAuth::users(&["owner"]).session("boss", yuuka_test_support::admin("boss"));
        let app = TestApp::with_auth(super::routes(), auth, db);
        for token in ["owner", "boss"] {
            let (st, _) = send(&app, "POST", "/api/bots", token, r#"{"name":"a"}"#).await;
            assert_eq!(st, StatusCode::OK, "{token}");
            let (st, body) = send(&app, "POST", "/api/bots", token, r#"{"name":"b"}"#).await;
            assert_eq!(st, StatusCode::BAD_REQUEST, "{token}");
            assert_eq!(body["message"], "Botは 1 件までです。");
        }
    }
}
