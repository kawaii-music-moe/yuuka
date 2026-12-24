//! cron（マクロ定期実行）用の**全ユーザー横断走査**（§3.6・現行 `playbookScheduleService` の
//! `startPlaybookScheduleService` の全件読み込み・`createRun`/`finishRun`）。
//!
//! 通常の `UserScope` 経路から**隔離**するため、各メソッドは [`CrossUserAccess`] 証憑を要求する
//! （横断アクセスは cron/バッチ起点でしか作れない・§7.3）。cron 式の due 判定は croner を持つ
//! 上位（`yuuka-services`）が [`DueSchedule`] を受けて評価する（本 crate は croner 非依存を保つ）。

use rusqlite::{params, Row};
use yuuka_core::{CrossUserAccess, DbError};
use yuuka_db::{execute_changed, map_sqlite, query_all};

use crate::repo::PlaybookRepo;

/// 有効な（`enabled=1`）定期実行スケジュール（cron 専用・内部所有者列を含む）。
///
/// due 判定に必要な `cron_expression`/`due_from`、実行に必要な所有者 `user_id`・
/// 通知先 `bot_id`・対象 `playbook_name` を持つ（クリーンビュー `PlaybookSchedule` とは別型）。
#[derive(Debug, Clone)]
pub struct DueSchedule {
    pub id: i64,
    pub user_id: String,
    pub bot_id: String,
    pub playbook_name: String,
    pub cron_expression: String,
    /// この時刻（DB 形式）より後の予定が過ぎていれば実行する。
    pub due_from: String,
}

/// `due_from` が無いのは、列が無かった版で登録した行だけ。その版と同じく、前回の実行か登録から数える。
const ENABLED_COLUMNS: &str = "id, user_id, bot_id, playbook_name, cron_expression, \
     COALESCE(due_from, last_run_at, created_at) AS due_from";

impl PlaybookRepo<'_> {
    /// 有効なスケジュールを**全ユーザー横断**で返す（Node `startPlaybookScheduleService` の
    /// `SELECT * FROM playbook_schedules WHERE enabled = 1`）。due 判定は呼び出し側。
    ///
    /// # Errors
    /// クエリ失敗時 [`DbError`]。
    pub async fn list_enabled_schedules(
        &self,
        _cron: CrossUserAccess,
    ) -> Result<Vec<DueSchedule>, DbError> {
        self.read
            .read(move |conn| {
                let sql = format!(
                    "SELECT {ENABLED_COLUMNS} FROM playbook_schedules \
                     WHERE enabled = 1 ORDER BY id ASC"
                );
                query_all(conn, &sql, [], row_to_due)
            })
            .await
    }

    /// 実行を始める。スケジュールの前回の実行と予定を数え始める時刻を `now` へ進め、`playbook_runs` に
    /// `running` 行を作って run id を返す。走査の後で本人が止めたか消していれば `None`（実行しない）。
    ///
    /// 終わってからではなく始める前に進めるのは、途中で止まったマクロを毎分やり直さないため（マクロは
    /// 予定や家計の登録もするので、同じ回を 2 度実行しない）。
    ///
    /// # Errors
    /// 書き込み失敗時 [`DbError`]。
    pub async fn start_run(
        &self,
        _cron: CrossUserAccess,
        schedule: &DueSchedule,
        now: String,
    ) -> Result<Option<i64>, DbError> {
        let schedule = schedule.clone();
        self.writer
            .transaction(move |tx| {
                let started = execute_changed(
                    tx,
                    "UPDATE playbook_schedules \
                     SET last_run_at = ?2, due_from = ?2, updated_at = datetime('now', 'localtime') \
                     WHERE id = ?1 AND enabled = 1",
                    params![schedule.id, now],
                )?;
                if !started {
                    return Ok(None);
                }
                tx.execute(
                    "INSERT INTO playbook_runs \
                       (schedule_id, user_id, bot_id, playbook_name, status) \
                     VALUES (?1, ?2, ?3, ?4, 'running')",
                    params![
                        schedule.id,
                        schedule.user_id,
                        schedule.bot_id,
                        schedule.playbook_name
                    ],
                )
                .map_err(map_sqlite)?;
                Ok(Some(tx.last_insert_rowid()))
            })
            .await
    }

    /// 実行を確定する（Node `finishRun`・`status`/`output`/`finished_at` を更新）。
    ///
    /// # Errors
    /// 更新失敗時 [`DbError`]。
    pub async fn record_run_finish(
        &self,
        _cron: CrossUserAccess,
        run_id: i64,
        status: &str,
        output: String,
    ) -> Result<(), DbError> {
        let status = status.to_owned();
        self.writer
            .transaction(move |tx| {
                tx.execute(
                    "UPDATE playbook_runs \
                     SET status = ?1, output = ?2, finished_at = datetime('now', 'localtime') \
                     WHERE id = ?3",
                    params![status, output, run_id],
                )
                .map_err(map_sqlite)?;
                Ok(())
            })
            .await
    }
}

fn row_to_due(row: &Row) -> rusqlite::Result<DueSchedule> {
    Ok(DueSchedule {
        id: row.get("id")?,
        user_id: row.get("user_id")?,
        bot_id: row.get("bot_id")?,
        playbook_name: row.get("playbook_name")?,
        cron_expression: row.get("cron_expression")?,
        due_from: row.get("due_from")?,
    })
}
