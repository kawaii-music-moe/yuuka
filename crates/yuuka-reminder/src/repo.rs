//! `ReminderRepo` — `UserScope` 束縛のデータアクセス（分離キーを型で強制）。
//!
//! 全クエリは `WHERE user_id = ? AND bot_id = ?` を必須にし、`&UserScope` を取ることで
//! 「user_id/bot_id 無しクエリ」を型で不能化する。読みは [`ReadPool`]、書きは
//! [`WriterHandle`]（BEGIN IMMEDIATE）へ送る。cron 用の全件走査（listDuePending /
//! markSent / rescheduleRepeat）は [`crate::cron`]（`CrossUserAccess` 証憑必須）へ隔離した。

use rusqlite::{params, Row};
use yuuka_core::scope::ScopedRepo;
use yuuka_core::{DbError, UserScope};
use yuuka_db::{map_sqlite, ReadPool, WriterHandle};
use yuuka_web::Db;

use crate::dto::{NewReminder, Reminder};
use crate::notify_target::UserNotifyTarget;

/// 返却列（クリーンビュー・内部列 user_id/bot_id は含めない）。
const REMINDER_COLUMNS: &str = "id, message, trigger_at, repeat_rule, target_type, target_id, \
     status, source, source_id, created_at";

/// reminder リポジトリ（DB ハンドルを借用する軽量ラッパ・per-request 構築）。
pub struct ReminderRepo<'a> {
    pub(crate) read: &'a ReadPool,
    pub(crate) writer: &'a WriterHandle,
}

impl ScopedRepo for ReminderRepo<'_> {}

impl<'a> ReminderRepo<'a> {
    /// 共有 DB ハンドルから構築する。
    #[must_use]
    pub fn new(db: &'a Db) -> Self {
        Self {
            read: &db.read,
            writer: &db.writer,
        }
    }

    /// スコープ内のリマインドを返す。
    ///
    /// `include_all=false` は `status='pending'` のみを `trigger_at` 昇順。
    /// `include_all=true` は全 status を pending 優先・`trigger_at` 昇順（Node parity）。
    ///
    /// # Errors
    /// クエリ失敗時 [`DbError`]。
    pub async fn list(
        &self,
        scope: &UserScope,
        include_all: bool,
    ) -> Result<Vec<Reminder>, DbError> {
        let (uid, bid) = scope_keys(scope);
        self.read
            .read(move |conn| {
                let sql = if include_all {
                    format!(
                        "SELECT {REMINDER_COLUMNS} FROM reminders \
                         WHERE user_id = ?1 AND bot_id = ?2 \
                         ORDER BY CASE status WHEN 'pending' THEN 0 ELSE 1 END, \
                         trigger_at ASC, id ASC"
                    )
                } else {
                    format!(
                        "SELECT {REMINDER_COLUMNS} FROM reminders \
                         WHERE user_id = ?1 AND bot_id = ?2 AND status = 'pending' \
                         ORDER BY trigger_at ASC, id ASC"
                    )
                };
                let mut stmt = conn.prepare(&sql).map_err(map_sqlite)?;
                let rows = stmt
                    .query_map(params![uid, bid], row_to_reminder)
                    .map_err(map_sqlite)?;
                let mut out = Vec::new();
                for row in rows {
                    out.push(row.map_err(map_sqlite)?);
                }
                Ok(out)
            })
            .await
    }

    /// スコープ内の単一リマインドを取得する（無ければ `None`）。
    ///
    /// # Errors
    /// クエリ失敗時 [`DbError`]。
    pub async fn get(&self, scope: &UserScope, id: i64) -> Result<Option<Reminder>, DbError> {
        let (uid, bid) = scope_keys(scope);
        self.read
            .read(move |conn| {
                let sql = format!(
                    "SELECT {REMINDER_COLUMNS} FROM reminders \
                     WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3"
                );
                let mut stmt = conn.prepare(&sql).map_err(map_sqlite)?;
                let mut rows = stmt
                    .query_map(params![id, uid, bid], row_to_reminder)
                    .map_err(map_sqlite)?;
                match rows.next() {
                    Some(row) => Ok(Some(row.map_err(map_sqlite)?)),
                    None => Ok(None),
                }
            })
            .await
    }

    /// リマインドを作成し、作成後の行を返す。
    ///
    /// `target_type` が `"dm"`/`"channel"` でなければ（未指定含む）ユーザー設定の既定送信先
    /// （users.notify_target_*）を保存する。`target_id` は明示値を優先し、無ければ既定送信先の ID
    /// （現行 `reminderFunctions.ts` / `reminderRoutes.ts` の送信先解決）。`source` は `"manual"` 固定。
    /// trigger_at は [`yuuka_core::datetime::input_to_db_local`] で DB 形式へ正規化する（**B4**: Node
    /// `reminderRepo.add` と同位置。LLM/Web の `T` 区切り ISO を空白区切りへ揃え cron の字句比較を
    /// 正す）。
    /// cron 検証と過去日時の保護は addReminder ツール側で行う。
    ///
    /// # Errors
    /// 既定送信先の取得・挿入・作成後の取得失敗時 [`DbError`]。
    pub async fn add(&self, scope: &UserScope, input: NewReminder) -> Result<Reminder, DbError> {
        let (uid, bid) = scope_keys(scope);
        // trigger_at を DB 形式へ正規化（正規化不能な想定外入力は原文維持＝非破壊）。
        let trigger_at = yuuka_core::datetime::input_to_db_local(&input.trigger_at)
            .unwrap_or_else(|| input.trigger_at.clone());
        let id = self
            .writer
            .transaction(move |tx| {
                let (target_type, target_id) = match input.target_type.as_deref() {
                    Some("channel") => ("channel", input.target_id),
                    Some("dm") => ("dm", input.target_id),
                    Some("web") => ("web", None),
                    Some("device") => ("device", input.target_id),
                    _ => match crate::notify_target::query(tx, &uid)? {
                        UserNotifyTarget::Channel(id) => ("channel", input.target_id.or(Some(id))),
                        UserNotifyTarget::Dm => ("dm", input.target_id),
                        UserNotifyTarget::Web => ("web", None),
                        UserNotifyTarget::Device(id) => ("device", Some(id.to_string())),
                    },
                };
                tx.execute(
                    "INSERT INTO reminders \
                       (user_id, bot_id, message, trigger_at, repeat_rule, target_type, \
                        target_id, status, source, source_id, created_at) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', 'manual', NULL, \
                             datetime('now', 'localtime'))",
                    params![
                        uid,
                        bid,
                        input.message,
                        trigger_at,
                        input.repeat_rule,
                        target_type,
                        target_id,
                    ],
                )
                .map_err(map_sqlite)?;
                Ok(tx.last_insert_rowid())
            })
            .await?;
        self.get(scope, id)
            .await?
            .ok_or_else(|| DbError::Operation("inserted reminder not found".to_owned()))
    }

    /// リマインドをキャンセル（status=cancelled、`pending` のみ対象）し更新後の行を返す。
    ///
    /// pending でない／存在しない場合は `None`。route 側は `None` のとき [`Self::get`] で
    /// 実在を確かめ、Node パリティで **不在→404／実在するが pending でない→409** を区別する。
    ///
    /// # Errors
    /// 更新・取得失敗時 [`DbError`]。
    pub async fn cancel(&self, scope: &UserScope, id: i64) -> Result<Option<Reminder>, DbError> {
        let (uid, bid) = scope_keys(scope);
        let changed = self
            .writer
            .transaction(move |tx| {
                let n = tx
                    .execute(
                        "UPDATE reminders SET status = 'cancelled' \
                         WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3 AND status = 'pending'",
                        params![id, uid, bid],
                    )
                    .map_err(map_sqlite)?;
                Ok(n > 0)
            })
            .await?;
        if changed {
            self.get(scope, id).await
        } else {
            Ok(None)
        }
    }

    /// リマインドを削除する（削除できたら `true`）。
    ///
    /// # Errors
    /// 削除失敗時 [`DbError`]。
    pub async fn delete(&self, scope: &UserScope, id: i64) -> Result<bool, DbError> {
        let (uid, bid) = scope_keys(scope);
        self.writer
            .transaction(move |tx| {
                let n = tx
                    .execute(
                        "DELETE FROM reminders WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3",
                        params![id, uid, bid],
                    )
                    .map_err(map_sqlite)?;
                Ok(n > 0)
            })
            .await
    }
}

/// スコープから所有 String キーを取り出す（`spawn_blocking` の `'static` クロージャ用）。
fn scope_keys(scope: &UserScope) -> (String, String) {
    (
        scope.user_id().as_str().to_owned(),
        scope.bot_id().as_str().to_owned(),
    )
}

/// SQLite 行を [`Reminder`] へ変換する。
fn row_to_reminder(row: &Row) -> rusqlite::Result<Reminder> {
    Ok(Reminder {
        id: row.get("id")?,
        message: row.get("message")?,
        trigger_at: row.get("trigger_at")?,
        repeat_rule: row.get("repeat_rule")?,
        target_type: row.get("target_type")?,
        target_id: row.get("target_id")?,
        status: row.get("status")?,
        source: row.get("source")?,
        source_id: row.get("source_id")?,
        created_at: row.get("created_at")?,
    })
}
