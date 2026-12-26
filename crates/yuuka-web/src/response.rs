//! 成功応答の定型（失敗側は [`crate::error`]）。
//!
//! 各ドメインのルートが `(StatusCode::OK, Json(json!(..))).into_response()` と
//! `{success, message}` の組み立てを書き写していたものをここへ集約する。

use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

/// 200 で任意の JSON 本文を返す。
pub fn json_ok(body: Value) -> Response {
    Json(body).into_response()
}

/// 200 `{success: true, message}`。
pub fn ok_message(message: &str) -> Response {
    outcome_message(true, message)
}

/// 200 `{success, message}`（「対象が無かった」等を 200 の `success: false` で返す Node 互換の応答用）。
pub fn outcome_message(success: bool, message: &str) -> Response {
    json_ok(json!({ "success": success, "message": message }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    #[tokio::test]
    async fn messages_are_200_json() {
        for (response, success) in [
            (ok_message("完了"), true),
            (outcome_message(false, "完了"), false),
        ] {
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(response.headers()["content-type"], "application/json");
            let body = axum::body::to_bytes(response.into_body(), 1024)
                .await
                .unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(body, json!({ "success": success, "message": "完了" }));
        }
    }
}
