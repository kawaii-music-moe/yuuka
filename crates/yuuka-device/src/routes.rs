//! 端末連携の HTTP API（Android アプリ専用・Bearer トークンのみ）。
//!
//! - `GET /api/client/device/events?boot=&after=&wait=&caps=`: ロングポーリング（[`DeviceHub::poll`]）。
//!   `caps` は端末が許可している機能のカンマ区切り（`location,alarm`）。
//! - `POST /api/client/device/commands/{id}`: コマンドの結果（[`CommandResult`]）を返す。
//!   宛先が無い（期限切れ・他人のコマンド）なら 404。
//!
//! Cookie を受け付けない [`BearerUser`] にして、ブラウザ経由の CSRF でコマンドの結果を差し込めないようにする。

use std::collections::HashSet;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::http::{header, HeaderMap};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use yuuka_web::{AppState, BearerUser, Db};

use crate::hub::{CommandResult, DeviceHub, PollResponse};

/// 既定の待ち時間（秒）。
const DEFAULT_WAIT_SECS: u64 = 45;

/// 端末連携のルータ。
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/client/device/events", get(events))
        .route("/api/client/device/commands/{id}", post(command_result))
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

fn parse_caps(raw: Option<&str>) -> HashSet<String> {
    raw.unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 32)
        .take(16)
        .map(str::to_owned)
        .collect()
}

async fn events(
    user: BearerUser,
    State(db): State<Db>,
    headers: HeaderMap,
    Query(q): Query<EventsQuery>,
) -> Json<PollResponse> {
    let wait = Duration::from_secs(q.wait.unwrap_or(DEFAULT_WAIT_SECS));
    // どの端末か（通知先「デバイス」の宛先）。常駐接続をはじめた端末を Android の端末として記録する。
    let device = match bearer_token(&headers) {
        Some(tok) => crate::token::android_device_id(&db, &user.0.user_id, tok).await,
        None => None,
    };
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
