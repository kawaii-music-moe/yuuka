//! 会話コンテキストのリセット境界（floor）。
//!
//! 永続ログ（`message_logs`）は消さず、境界を現在の最大 id へ進めることで、以降のコンテキスト再構築が
//! 過去の発言を復元しないようにする。境界は `system_settings` に文字列の整数で持つ。
//! キーの書式と進め方は、会話エンジン（yuuka-orchestrator）と管理画面（yuuka-integrated）の両方が使う
//! 契約なので、読み書きで食い違わないようここに 1 つだけ置く。

use rusqlite::{params, Connection};
use yuuka_core::DbError;

use crate::{map_sqlite, query_opt};

/// 秘書コンテキストの境界キー（Node `contextFloorKey`）。**Discord 専用**（後方互換のため `source`
/// 導入前からの書式のまま維持し、既存の境界を引き継ぐ）。
#[must_use]
pub fn secretary_key(user_id: &str, bot_id: &str) -> String {
    format!("context_floor:{bot_id}:{user_id}")
}

/// owner DM（汎用モード）の境界キー（Node `botDmContextFloorKey`）。秘書と分けて互いのリセットが
/// 干渉しないようにする（ログの行自体は `guild_id IS NULL` で秘書と共有）。
#[must_use]
pub fn bot_dm_key(user_id: &str, bot_id: &str) -> String {
    format!("context_floor:{bot_id}:dm:{user_id}")
}

/// PWA コンテキストの境界キー（issue #33/#38: Discord とは別軸で管理する）。
///
/// Node の `source` 導入（8/14 merge bb97bae）は読み書きのキーだけを分け、`clearContext` を据え置いた
/// ため「リセットしても消えない」バグ（issue #38）を生んだ。Rust では**読み出しとリセットが必ずこの
/// 同じ関数を経由する**ようにして、同種のキー不一致を構造的に起こせなくする。
#[must_use]
pub fn pwa_key(user_id: &str, bot_id: &str) -> String {
    format!("context_floor:{bot_id}:pwa:{user_id}")
}

/// 境界 `floor_key` を読む。これより後の id だけがコンテキストに入る（リセットしたことが無ければ 0）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub fn read(conn: &Connection, floor_key: &str) -> Result<i64, DbError> {
    Ok(query_opt(
        conn,
        "SELECT value FROM system_settings WHERE key = ?1",
        params![floor_key],
        |r| r.get::<_, String>(0),
    )?
    .and_then(|v| v.parse::<i64>().ok())
    .unwrap_or(0))
}

/// 境界 `floor_key` を、対象ログの現在の最大 id へ進める（ログが無ければ何もしない）。
///
/// `source` を渡すとその経路（`'pwa'` など）のログだけを対象にする。書き込み Tx の中で呼ぶこと。
///
/// # Errors
/// 読み書きの失敗時 [`DbError`]。
pub fn advance(
    conn: &Connection,
    floor_key: &str,
    user_id: &str,
    bot_id: &str,
    source: Option<&str>,
) -> Result<(), DbError> {
    let max_id: Option<i64> = conn
        .query_row(
            "SELECT MAX(id) FROM message_logs \
             WHERE user_id = ?1 AND bot_id = ?2 AND (?3 IS NULL OR source = ?3)",
            params![user_id, bot_id, source],
            |r| r.get(0),
        )
        .map_err(map_sqlite)?;
    if let Some(max_id) = max_id {
        conn.execute(
            "INSERT INTO system_settings (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, \
             updated_at = datetime('now', 'localtime')",
            params![floor_key, max_id.to_string()],
        )
        .map_err(map_sqlite)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_starts_from_zero_and_follows_advance() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE system_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at TEXT);
             CREATE TABLE message_logs (id INTEGER PRIMARY KEY, user_id TEXT, bot_id TEXT, source TEXT);
             INSERT INTO message_logs VALUES (7, 'u', 'b', 'discord'), (9, 'u', 'b', 'pwa');",
        )
        .unwrap();
        let key = secretary_key("u", "b");
        assert_eq!(read(&conn, &key).unwrap(), 0);
        advance(&conn, &key, "u", "b", Some("discord")).unwrap();
        assert_eq!(read(&conn, &key).unwrap(), 7);
        advance(&conn, &key, "u", "b", None).unwrap();
        assert_eq!(read(&conn, &key).unwrap(), 9);

        // 壊れた値は、リセットしていないのと同じに扱う。
        conn.execute("UPDATE system_settings SET value = 'x'", [])
            .unwrap();
        assert_eq!(read(&conn, &key).unwrap(), 0);
    }
}
