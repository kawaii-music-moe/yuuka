//! Web Push の登録と設定の API（PWA が使う・本人のみ）。
//!
//! - `GET /api/me/push-subscriptions`: 公開鍵・設定・登録済みの端末の宛先。
//! - `POST /api/me/push-subscriptions`: この端末を登録する（本文はブラウザの `PushSubscription.toJSON()`）。
//! - `DELETE /api/me/push-subscriptions`: `{ "endpoint": "…" }` の端末か、`{ "all": true }` ですべての登録を外す。
//! - `PUT /api/me/push-settings`: `{ "enabled"?: bool, "hideContent"?: bool }`。

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use yuuka_web::error::{bad_request, not_found, status_json};
use yuuka_web::response::json_ok;
use yuuka_web::{ApiError, AppState, AuthenticatedUser, Db};

use super::crypto::{encrypt, ClientKeys};
use super::{parse_endpoint, public_key, store};

/// 宛先の URL の長さの上限（実物は 200〜500 文字ほど）。
const MAX_ENDPOINT_LEN: usize = 2048;

/// Web Push のルータ。
pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/me/push-subscriptions",
            get(show).post(subscribe).delete(unsubscribe),
        )
        .route("/api/me/push-settings", put(update_settings))
}

async fn show(user: AuthenticatedUser, State(db): State<Db>) -> Result<Response, ApiError> {
    let Some(push) = store::user_push(&db, &user.0.user_id).await? else {
        return Ok(not_found("ユーザーが見つかりません。"));
    };
    Ok(json_ok(json!({
        "success": true,
        // null ならこのサーバーでは Web Push を使えない。
        "publicKey": public_key(),
        "enabled": push.enabled,
        "hideContent": push.hide_content,
        "discordLinked": push.discord_linked,
        "endpoints": push.endpoints,
    })))
}

#[derive(Deserialize)]
struct SubscribeBody {
    endpoint: String,
    keys: SubscribeKeys,
}

#[derive(Deserialize)]
struct SubscribeKeys {
    p256dh: String,
    auth: String,
}

impl SubscribeBody {
    /// 通知を送れる登録か。鍵は実際に暗号化してみて確かめる。
    fn is_usable(&self) -> bool {
        self.endpoint.len() <= MAX_ENDPOINT_LEN
            && parse_endpoint(&self.endpoint).is_some()
            && ClientKeys::parse(&self.keys.p256dh, &self.keys.auth)
                .is_some_and(|keys| encrypt(&keys, b"").is_ok())
    }
}

async fn subscribe(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Json(body): Json<SubscribeBody>,
) -> Result<Response, ApiError> {
    if public_key().is_none() {
        return Ok(status_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "このサーバーではプッシュ通知を使えません。",
        ));
    }
    if !body.is_usable() {
        return Ok(bad_request("プッシュ通知の登録内容が正しくありません。"));
    }
    store::subscribe(
        &db,
        &user.0.user_id,
        &body.endpoint,
        &body.keys.p256dh,
        &body.keys.auth,
    )
    .await?;
    Ok(json_ok(json!({ "success": true })))
}

#[derive(Deserialize)]
struct UnsubscribeBody {
    #[serde(default)]
    endpoint: Option<String>,
    #[serde(default)]
    all: bool,
}

async fn unsubscribe(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Json(body): Json<UnsubscribeBody>,
) -> Result<Response, ApiError> {
    if body.endpoint.is_none() && !body.all {
        return Ok(bad_request("登録を外す端末を指定してください。"));
    }
    let endpoint = body.endpoint.as_deref().filter(|_| !body.all);
    let removed = store::unsubscribe(&db, &user.0.user_id, endpoint).await?;
    Ok(json_ok(json!({ "success": true, "removed": removed })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsBody {
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    hide_content: Option<bool>,
}

async fn update_settings(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Json(body): Json<SettingsBody>,
) -> Result<Response, ApiError> {
    store::update_settings(&db, &user.0.user_id, body.enabled, body.hide_content).await?;
    Ok(json_ok(json!({ "success": true })))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use yuuka_test_support::{TestApp, TestDb};

    fn app() -> TestApp {
        let db = TestDb::migrated();
        db.seed_users(&["u", "other"]);
        TestApp::new(routes(), db)
    }

    #[tokio::test]
    async fn settings_are_shown_and_updated() {
        let app = app();
        let shown = app.get("/api/me/push-subscriptions").await;
        assert_eq!(shown.status, StatusCode::OK);
        let shown = shown.json();
        assert_eq!(shown["enabled"], true);
        assert_eq!(shown["hideContent"], false);
        assert_eq!(shown["discordLinked"], false);

        let res = app
            .put("/api/me/push-settings")
            .json(json!({ "enabled": false, "hideContent": true }))
            .await;
        assert_eq!(res.status, StatusCode::OK);
        let shown = app.get("/api/me/push-subscriptions").await.json();
        assert_eq!(shown["enabled"], false);
        assert_eq!(shown["hideContent"], true);

        let anonymous = app.get("/api/me/push-subscriptions").anonymous().await;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }

    /// 起動時の初期化（VAPID の鍵）が済んでいなければ登録は受け付けない。
    #[tokio::test]
    async fn registration_needs_the_server_key() {
        let app = app();
        let res = app
            .post("/api/me/push-subscriptions")
            .json(json!({
                "endpoint": "https://push.example/1",
                "keys": { "p256dh": "k", "auth": "a" },
            }))
            .await;
        assert_eq!(res.status, StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn only_own_devices_can_be_removed() {
        let app = app();
        for (user, n) in [("u", 1), ("u", 2), ("other", 3)] {
            store::subscribe(
                app.db(),
                user,
                &format!("https://push.example/{n}"),
                "k",
                "a",
            )
            .await
            .unwrap();
        }
        let remove = |body: serde_json::Value| app.delete("/api/me/push-subscriptions").json(body);
        assert_eq!(remove(json!({})).await.status, StatusCode::BAD_REQUEST);
        let other = remove(json!({ "endpoint": "https://push.example/3" })).await;
        assert_eq!(other.json()["removed"], 0);
        let one = remove(json!({ "endpoint": "https://push.example/1" })).await;
        assert_eq!(one.json()["removed"], 1);
        assert_eq!(remove(json!({ "all": true })).await.json()["removed"], 1);
    }

    #[test]
    fn unusable_registrations_are_refused() {
        let body = |endpoint: &str, p256dh: &str| SubscribeBody {
            endpoint: endpoint.to_owned(),
            keys: SubscribeKeys {
                p256dh: p256dh.to_owned(),
                auth: "BTBZMqHH6r4Tts7J_aSIgg".to_owned(),
            },
        };
        let key = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
        assert!(body("https://push.example/1", key).is_usable());
        assert!(!body("https://push.example/1", "broken").is_usable());
        assert!(!body("https://192.168.0.1/1", key).is_usable());
        let long = format!("https://push.example/{}", "x".repeat(MAX_ENDPOINT_LEN));
        assert!(!body(&long, key).is_usable());
    }
}
