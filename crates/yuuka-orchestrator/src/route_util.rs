//! Bot 管理系ルート（bot・bot 属性・共有・利用申請）で共用する小さなヘルパー。

use serde_json::Value;

/// JSON 本文の文字列フィールドを trim して取り出す（不在・非文字列は空文字）。
pub(crate) fn str_field(body: &Value, key: &str) -> String {
    body.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_owned()
}

/// `^\d{5,25}$`（Node `isSnowflake`）。
pub(crate) fn is_snowflake(value: &str) -> bool {
    let len = value.len();
    (5..=25).contains(&len) && value.bytes().all(|b| b.is_ascii_digit())
}
