//! `ReminderRepo` — `UserScope` 束縛のデータアクセス（分離キーを型で強制）。
//!
//! 全クエリは `WHERE user_id = ? AND bot_id = ?` を必須にし、`&UserScope` を取ることで
//! 「user_id/bot_id 無しクエリ」を型で不能化する。読みは [`ReadPool`]、書きは
//! [`WriterHandle`]（BEGIN IMMEDIATE）へ送る。cron 用の全件走査（listDuePending /
//! markSent / rescheduleRepeat）は [`crate::cron`]（`CrossUserAccess` 証憑必須）へ隔離した。

use rusqlite::{params, Row};
use yuuka_core::scope::ScopedRepo;
use yuuka_core::{DbError, LimitedItem, Limits, UserScope};
use yuuka_db::limits::ensure_can_add;
use yuuka_db::{
    execute_changed, map_sqlite, query_all, query_opt, scope_keys, ReadPool, WriterHandle,
};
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
    limits: Limits,
}

impl ScopedRepo for ReminderRepo<'_> {}

impl<'a> ReminderRepo<'a> {
    /// 共有 DB ハンドルから構築する。
    #[must_use]
    pub fn new(db: &'a Db) -> Self {
        Self {
            read: &db.read,
            writer: &db.writer,
            limits: db.limits,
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
                query_all(conn, &sql, params![uid, bid], row_to_reminder)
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
                query_opt(conn, &sql, params![id, uid, bid], row_to_reminder)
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
    /// 利用者ごとの上限（件数・繰り返しの最短間隔）はここで確かめる。支払い予定の通知や Webhook 受信で
    /// 自動的に作られるリマインドは別の経路で入り、断らない（黙って通知が来なくなるため）が、件数には数える。
    ///
    /// # Errors
    /// 上限に当たったら [`DbError::LimitReached`]、既定送信先の取得・挿入・作成後の取得失敗時 [`DbError`]。
    pub async fn add(&self, scope: &UserScope, input: NewReminder) -> Result<Reminder, DbError> {
        let (uid, bid) = scope_keys(scope);
        // trigger_at を DB 形式へ正規化（正規化不能な想定外入力は原文維持＝非破壊）。
        let trigger_at = yuuka_core::datetime::input_to_db_local(&input.trigger_at)
            .unwrap_or_else(|| input.trigger_at.clone());
        let limits = self.limits;
        if let Some(rule) = &input.repeat_rule {
            limits.check_interval(rule)?;
        }
        let id = self
            .writer
            .transaction(move |tx| {
                ensure_can_add(tx, &limits, LimitedItem::Reminder, &uid)?;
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
                execute_changed(
                    tx,
                    "UPDATE reminders SET status = 'cancelled' \
                         WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3 AND status = 'pending'",
                    params![id, uid, bid],
                )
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
                execute_changed(
                    tx,
                    "DELETE FROM reminders WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3",
                    params![id, uid, bid],
                )
            })
            .await
    }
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
