//! 端末連携の HTTP API（Android アプリ専用・Bearer トークンのみ）。
//!
//! - `GET /api/client/device/events?boot=&after=&wait=&caps=`: ロングポーリング（[`DeviceHub::poll`]）。
//!   `caps` は端末が許可している機能のカンマ区切り（`location,alarm`）。
//!   FCM で起こされたアプリは `wait=0` で一度だけ読む。
//! - `POST /api/client/device/commands/{id}`: コマンドの結果（[`CommandResult`]）を返す。
//!   宛先が無い（期限切れ・他人のコマンド）なら 404。
//! - `GET /api/client/device/push-config`: アプリが Firebase を初期化する値（FCM を使わないサーバーは `enabled: false`）。
//! - `PUT /api/client/device/push`: この端末の FCM トークンと許可している機能を登録する（[`crate::push`]）。
//! - `DELETE /api/client/device/push`: 登録を外す（ログアウト・通知をオフにしたとき）。
//!
//! Cookie を受け付けない [`BearerUser`] にして、ブラウザ経由の CSRF でコマンドの結果を差し込めないようにする。

use std::collections::HashSet;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::http::{header, HeaderMap};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use yuuka_web::{AppState, BearerUser, Db};

use crate::hub::{CommandResult, DeviceHub, PollResponse};
use crate::push::ClientConfig;
use crate::token::parse_caps;

/// 既定の待ち時間（秒）。
const DEFAULT_WAIT_SECS: u64 = 45;

/// 端末連携のルータ。
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/client/device/events", get(events))
        .route("/api/client/device/commands/{id}", post(command_result))
        .route("/api/client/device/push-config", get(push_config))
        .route(
            "/api/client/device/push",
            put(push_register).delete(push_unregister),
        )
}

#[derive(Debug, Deserialize)]
struct EventsQuery {
    #[serde(default)]
    boot: Option<String>,
    #[serde(default)]
    after: Option<u64>,
    #[serde(default)]
    wait: Option<u64>,
    #[serde(default)]
    caps: Option<String>,
}

async fn events(
    user: BearerUser,
    State(db): State<Db>,
    headers: HeaderMap,
    Query(q): Query<EventsQuery>,
) -> Json<PollResponse> {
    let wait = Duration::from_secs(q.wait.unwrap_or(DEFAULT_WAIT_SECS));
    // どの端末か（通知先「デバイス」の宛先）。イベントを読みに来た端末を Android の端末として記録する。
    let device = this_device(&db, &user, &headers).await;
    let response = DeviceHub::global()
        .poll_device(
            &user.0.user_id,
            device,
            q.boot.as_deref().filter(|b| !b.is_empty()),
            q.after,
            wait,
            parse_caps(q.caps.as_deref()),
        )
        .await;
    Json(response)
}

/// `Authorization: Bearer <token>` の生トークン。
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, rest) = raw.split_once(char::is_whitespace)?;
    let tok = rest.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !tok.is_empty()).then_some(tok)
}

/// `GET /api/client/device/push-config` の応答。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PushConfigView {
    /// サーバーが FCM で端末を起こせるか。
    enabled: bool,
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    config: Option<ClientConfig>,
}

async fn push_config(_user: BearerUser) -> Json<PushConfigView> {
    let config = crate::push::client_config();
    Json(PushConfigView {
        enabled: config.is_some(),
        config,
    })
}

#[derive(Debug, Deserialize)]
struct PushRegistration {
    /// FCM の登録トークン。
    token: String,
    /// 端末が許可している機能（`location`・`alarm`）。
    #[serde(default)]
    caps: Vec<String>,
}

/// FCM の登録トークンの長さの上限（実物は 200 文字ほど）。
const MAX_PUSH_TOKEN_LEN: usize = 4096;

async fn push_register(
    user: BearerUser,
    State(db): State<Db>,
    headers: HeaderMap,
    Json(body): Json<PushRegistration>,
) -> StatusCode {
    if crate::push::client_config().is_none() {
        return StatusCode::NOT_FOUND;
    }
    let token = body.token.trim();
    if token.is_empty() || token.len() > MAX_PUSH_TOKEN_LEN {
        return StatusCode::BAD_REQUEST;
    }
    let Some(device) = this_device(&db, &user, &headers).await else {
        return StatusCode::UNAUTHORIZED;
    };
    let caps = parse_caps(Some(&body.caps.join(",")));
    if let Err(e) = crate::token::set_push(&db, device, Some(token), &caps).await {
        tracing::warn!(error = %e, "FCM のトークンを保存できません");
        return StatusCode::INTERNAL_SERVER_ERROR;
    }
    DeviceHub::global().register_push_device(&user.0.user_id, device, caps);
    StatusCode::NO_CONTENT
}

async fn push_unregister(user: BearerUser, State(db): State<Db>, headers: HeaderMap) -> StatusCode {
    let Some(device) = this_device(&db, &user, &headers).await else {
        return StatusCode::UNAUTHORIZED;
    };
    if let Err(e) = crate::token::set_push(&db, device, None, &HashSet::new()).await {
        tracing::warn!(error = %e, "FCM のトークンを消せません");
        return StatusCode::INTERNAL_SERVER_ERROR;
    }
    DeviceHub::global().unregister_push_device(&user.0.user_id, device);
    StatusCode::NO_CONTENT
}

/// 要求してきた端末の端末トークン ID（Android の端末として記録する）。
async fn this_device(db: &Db, user: &BearerUser, headers: &HeaderMap) -> Option<i64> {
    let tok = bearer_token(headers)?;
    crate::token::android_device_id(db, &user.0.user_id, tok).await
}

async fn command_result(
    user: BearerUser,
    Path(id): Path<String>,
    Json(result): Json<CommandResult>,
) -> StatusCode {
    if DeviceHub::global().complete(&user.0.user_id, &id, result) {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_are_trimmed_and_bounded() {
        let caps = parse_caps(Some(" location, alarm,,"));
        assert_eq!(caps.len(), 2);
        assert!(caps.contains("location") && caps.contains("alarm"));
        assert!(parse_caps(None).is_empty());
    }
}
