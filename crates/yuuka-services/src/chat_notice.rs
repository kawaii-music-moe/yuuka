//! 届いた通知をチャット画面（PWA・Android アプリ）にも残す。
//!
//! 通知の宛先 Bot のチャット履歴（`message_logs`・`source='pwa'`）へ、`is_notification=1` の
//! アシスタント行として保存する。チャットの返信ではないので次のように扱う。
//!
//! - `is_notice=1`: LLM コンテキストに入れない（定型の通知で会話の文脈を汚さない）。
//! - `is_notification=1`: 履歴 API が「お知らせ」として返し、クライアントは応答待ちの完了とみなさない。
//!   取り残された会話の掃除（`fail_orphaned_pwa_turns`）も、この行を会話の最新行として数えない。

use rusqlite::params;
use yuuka_db::map_sqlite;
use yuuka_web::Db;

/// チャット履歴へ 1 件保存する。本文が空なら何もしない。失敗は通知の配信を止めない（ログだけ残す）。
pub(crate) async fn store(db: &Db, user_id: &str, bot_id: &str, body: &str) {
    let body = body.trim();
    if body.is_empty() {
        return;
    }
    let (user, bot, content) = (user_id.to_owned(), bot_id.to_owned(), body.to_owned());
    let result = db
        .writer
        .execute(move |conn| {
            conn.execute(
                "INSERT INTO message_logs \
                   (user_id, bot_id, discord_msg_id, role, content, reply_to_msg_id, source, \
                    is_notice, is_notification) \
                 VALUES (?1, ?2, NULL, 'assistant', ?3, NULL, 'pwa', 1, 1)",
                params![user, bot, content],
            )
            .map_err(map_sqlite)
        })
        .await;
    if let Err(e) = result {
        tracing::warn!(user_id, bot_id, error = %e, "通知をチャット履歴へ保存できない");
    }
}
