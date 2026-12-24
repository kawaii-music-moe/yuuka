//! 増え続ける記録の掃除。1 日 1 回と起動直後に、[`KEEP_DAYS`] 日を過ぎた行を消す。
//!
//! 対象は、動作を後から調べるための記録（[`TABLES`]）だけ。`audit_logs`（運営者が見る操作の記録）と
//! `web_notifications`（利用者が見る通知の一覧）は、いつまで残すかを見る人が決めるものなので、ここでは
//! 消さない。

use async_trait::async_trait;
use jiff::ZonedDateTime;
use rusqlite::params;
use yuuka_core::datetime::local_to_db_after;
use yuuka_core::DbError;
use yuuka_db::map_sqlite;
use yuuka_web::Db;

use crate::context::ServiceContext;
use crate::schedule::{CronService, Schedule};

/// 残す日数。
const KEEP_DAYS: i64 = 90;
/// 消す表と、行ができた時刻の列（ツールの実行実績・Webhook の受信履歴・マクロの実行履歴）。
const TABLES: [(&str, &str); 3] = [
    ("tool_outcomes", "created_at"),
    ("webhook_deliveries", "created_at"),
    ("playbook_runs", "started_at"),
];
/// 1 回の書き込みで消す行数。書き込みの経路は 1 本なので、たまった分を消す間、ほかの書き込みを待たせない。
const BATCH: usize = 500;

/// 古い記録を定期削除するサービス。
pub struct RecordRetentionService;

#[async_trait]
impl CronService for RecordRetentionService {
    fn name(&self) -> &'static str {
        "record_retention"
    }

    fn schedule(&self) -> Schedule {
        Schedule::DailyAt {
            hour: 4,
            minute: 40,
        }
    }

    async fn tick(&self, ctx: &ServiceContext) {
        let before = local_to_db_after(&ZonedDateTime::now(), -KEEP_DAYS * 24 * 60);
        for (table, column) in TABLES {
            match delete_before(&ctx.db, table, column, &before).await {
                Ok(0) => {}
                Ok(removed) => tracing::info!(table, removed, "🧹 古い記録を削除しました"),
                Err(e) => tracing::error!(table, error = %e, "古い記録の削除に失敗しました"),
            }
        }
    }
}

/// `table` の、`column` が `before`（DB 形式）より前の行を消し、件数を返す。
async fn delete_before(
    db: &Db,
    table: &'static str,
    column: &'static str,
    before: &str,
) -> Result<usize, DbError> {
    let mut total = 0;
    loop {
        let before = before.to_owned();
        let removed = db
            .writer
            .execute(move |conn| {
                conn.execute(
                    &format!(
                        "DELETE FROM {table} WHERE id IN \
                           (SELECT id FROM {table} WHERE {column} < ?1 LIMIT {BATCH})"
                    ),
                    params![before],
                )
                .map_err(map_sqlite)
            })
            .await?;
        total += removed;
        if removed < BATCH {
            return Ok(total);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{ctx_null, seeded_db};

    #[tokio::test]
    async fn deletes_only_records_past_the_retention_period() {
        let (db, dir) = seeded_db(&["u"]);
        // 91 日前と 89 日前。古いほうは、1 回の書き込みで消す行数を超えて入れる。
        dir.exec(
            "INSERT INTO webhook_endpoints (id, user_id, bot_id, name, token) \
               VALUES (1, 'u', 'b', 'w', 't'); \
             INSERT INTO playbook_schedules (id, user_id, bot_id, playbook_name, cron_expression) \
               VALUES (1, 'u', 'b', 'm', '0 8 * * *'); \
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 1200) \
             INSERT INTO tool_outcomes (user_id, bot_id, tool_name, status, created_at) \
               SELECT 'u', 'b', 't', 'success', datetime('now', 'localtime', '-91 days') FROM n; \
             INSERT INTO tool_outcomes (user_id, bot_id, tool_name, status, created_at) \
               VALUES ('u', 'b', 't', 'success', datetime('now', 'localtime', '-89 days')); \
             INSERT INTO webhook_deliveries (endpoint_id, user_id, payload, created_at) VALUES \
               (1, 'u', 'old', datetime('now', 'localtime', '-91 days')), \
               (1, 'u', 'new', datetime('now', 'localtime', '-89 days')); \
             INSERT INTO playbook_runs (schedule_id, user_id, bot_id, playbook_name, started_at) VALUES \
               (1, 'u', 'b', 'old', datetime('now', 'localtime', '-91 days')), \
               (1, 'u', 'b', 'new', datetime('now', 'localtime', '-89 days')); \
             INSERT INTO web_notifications (user_id, bot_id, content, created_at) \
               VALUES ('u', 'b', '通知', '2020-01-01 00:00:00');",
        );

        RecordRetentionService.tick(&ctx_null(db)).await;

        for table in [
            "tool_outcomes",
            "webhook_deliveries",
            "playbook_runs",
            // 利用者が見る一覧は消さない。
            "web_notifications",
        ] {
            let left: i64 = dir
                .conn()
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(left, 1, "{table}");
        }
    }
}
