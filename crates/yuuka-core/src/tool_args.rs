//! ツール実装で共通の引数読み取り・結果整形ヘルパー。
//!
//! 各ドメインクレートの `tools.rs` に同じ実装が複製されていたものをここへ集約する
//! （Gemini から届く `args` の読み方と `{success, message}` 形の結果を揃える）。

use serde_json::{json, Value};

use crate::error::ToolError;
use crate::scope::UserScope;
use crate::tool::{ToolContext, ToolOutcome};

/// `{success:true, message, ...extra}`。`extra` がオブジェクトならキーを平らに合流する。
#[must_use]
pub fn ok_payload(message: impl Into<String>, extra: Value) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("success".to_owned(), Value::Bool(true));
    obj.insert("message".to_owned(), Value::String(message.into()));
    if let Value::Object(map) = extra {
        for (k, v) in map {
            obj.insert(k, v);
        }
    }
    Value::Object(obj)
}

/// `{success:false, message}`。実行エラーではなく「妥当だが失敗」な結果。
#[must_use]
pub fn fail_payload(message: impl Into<String>) -> ToolOutcome {
    ToolOutcome::from_payload(json!({ "success": false, "message": message.into() }))
}

/// DB・サービスの失敗をツール実行エラーへ（握り潰さず Gemini へ `{success:false}` として返る・§8.4）。
#[must_use]
pub fn exec_err(e: impl std::fmt::Display) -> ToolError {
    ToolError::Execution(e.to_string())
}

/// ctx からデータ分離スコープを組む。
#[must_use]
pub fn scope_of(ctx: &ToolContext) -> UserScope {
    UserScope::new(ctx.user_id.clone(), ctx.bot_id.clone())
}

/// `asOptionalString`（trim 後空なら None）。
#[must_use]
pub fn arg_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// 整数、または整数文字列を i64 へ（小数は受け付けない）。
#[must_use]
pub fn arg_i64(args: &Value, key: &str) -> Option<i64> {
    let v = args.get(key)?;
    v.as_i64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
}

/// `asOptionalInt`（整数・有限の小数は `Math.trunc` 相当・整数文字列も許容）。
/// Gemini は number を f64 で送りうるため、小数を切り捨てて受ける。
#[must_use]
pub fn arg_i64_trunc(args: &Value, key: &str) -> Option<i64> {
    let v = args.get(key)?;
    if let Some(i) = v.as_i64() {
        return Some(i);
    }
    if let Some(f) = v.as_f64().filter(|f| f.is_finite()) {
        return Some(f.trunc() as i64);
    }
    v.as_str().and_then(|s| s.trim().parse::<i64>().ok())
}

/// 数値、または数値文字列を f64 へ（Node `Number(...)` 相当）。
#[must_use]
pub fn arg_f64(args: &Value, key: &str) -> Option<f64> {
    let v = args.get(key)?;
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ok_payload_flattens_extra_object() {
        let v = ok_payload("done", json!({ "id": 3 }));
        assert_eq!(v, json!({ "success": true, "message": "done", "id": 3 }));
        let v = ok_payload("done", Value::Null);
        assert_eq!(v, json!({ "success": true, "message": "done" }));
    }

    #[test]
    fn arg_readers_accept_numbers_and_numeric_strings() {
        let args = json!({ "s": "  x ", "e": "  ", "i": 5, "is": " 7 ", "f": 2.9, "fs": "1.5" });
        assert_eq!(arg_str(&args, "s").as_deref(), Some("x"));
        assert_eq!(arg_str(&args, "e"), None);
        assert_eq!(arg_i64(&args, "i"), Some(5));
        assert_eq!(arg_i64(&args, "is"), Some(7));
        assert_eq!(arg_i64(&args, "f"), None);
        assert_eq!(arg_i64_trunc(&args, "f"), Some(2));
        assert_eq!(arg_i64_trunc(&args, "is"), Some(7));
        assert_eq!(arg_f64(&args, "fs"), Some(1.5));
        assert_eq!(arg_f64(&args, "i"), Some(5.0));
    }
}
