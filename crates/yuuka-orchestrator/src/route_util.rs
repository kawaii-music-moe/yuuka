//! Bot 管理系ルート（bot・bot 属性・共有・利用申請）で共用する小さなヘルパー。

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

/// JSON 本文の文字列フィールドを trim して取り出す（不在・非文字列は空文字）。
pub(crate) fn str_field(body: &Value, key: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

/// `200 {success:true, message}`。
pub(crate) fn ok_message(message: &str) -> Response {
    (
        StatusCode::OK,
        Json(json!({ "success": true, "message": message })),
    )
        .into_response()
}

/// `^\d{5,25}$`（Node `isSnowflake`）。
pub(crate) fn is_snowflake(value: &str) -> bool {
    let len = value.len();
    (5..=25).contains(&len) && value.bytes().all(|b| b.is_ascii_digit())
}
