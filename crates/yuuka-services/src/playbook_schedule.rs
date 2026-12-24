//! マクロ（Playbook）定期実行サービス（§3.6・現行 `playbookScheduleService`）。
//!
//! Node は `node-cron` で schedule ごとにジョブを登録し発火時に `executePlaybook` を呼ぶ。Rust は
//! 他 cron サービス（reminder 等）と同じ **EveryMinute tick モデル**で、毎分「有効な全スケジュール」を
//! 走査し `cron_expression` の予定が `due_from` より後に来ていれば実行する（判定は
//! [`cron_util::latest_due`]・並行の処理は [`for_each_user`]。定期報告と共通）。実行は本人の Gemini
//! キー/データで（[`ServiceContext::playbook_runner`]・`ChatEngine` へのブリッジは supervisor が注入）。
//!
//! **意図的な tick-model 差分**: (1) Node は実行後に `updateLastRun` するが、tick モデルでは途中で止まった
//! 実行を毎分やり直してしまうため、**実行を始める前に進める**（[`PlaybookRepo::start_run`]。マクロが
//! 見つからないときも同じ）。(2) サーバーが止まっていた間に過ぎた予定は、**復帰した後の最初の tick で
//! 1 回だけ実行する**（いくつ過ぎていても 1 回。Node は node-cron の live tick だけで、取り戻さない）。

use async_trait::async_trait;
use jiff::ZonedDateTime;
use yuuka_core::datetime::{db_to_local, local_to_db};
use yuuka_core::text::truncate_chars;
use yuuka_core::{cron_util, BotId, DbError, UserId, UserScope};
use yuuka_playbook::cron::DueSchedule;
use yuuka_playbook::repo::PlaybookRepo;

use crate::context::ServiceContext;
use crate::notifier::Notification;
use crate::per_user::for_each_user;
use crate::schedule::{CronService, Schedule};

/// マクロ定期実行サービス。
pub struct PlaybookScheduleService;

#[async_trait]
impl CronService for PlaybookScheduleService {
    fn name(&self) -> &'static str {
        "playbook"
    }

    fn schedule(&self) -> Schedule {
        Schedule::EveryMinute
    }

    fn run_on_start(&self) -> bool {
        // 起動した直後は、通知先（Discord など）の準備が済んでいないことがある。止まっていた間の分は、
        // 次の分の tick が実行する。
        false
    }

    async fn tick(&self, ctx: &ServiceContext) {
        if let Err(e) = process_due_schedules(ctx, &ZonedDateTime::now()).await {
            tracing::error!(error = %e, "❌ マクロ定期実行の走査でエラー");
        }
    }
}

/// due な有効スケジュールを走査して実行する。
async fn process_due_schedules(ctx: &ServiceContext, now: &ZonedDateTime) -> Result<(), DbError> {
    let mut due = PlaybookRepo::new(&ctx.db)
        .list_enabled_schedules(ctx.cross)
        .await?;
    due.retain(|schedule| is_due(schedule, now));

    let (ctx, started_at) = (ctx.clone(), local_to_db(now));
    for_each_user(
        "マクロの定期実行",
        due,
        |schedule| schedule.user_id.as_str(),
        move |schedule| {
            let (ctx, started_at) = (ctx.clone(), started_at.clone());
            async move {
                if let Err(e) = execute(&ctx, &schedule, started_at).await {
                    tracing::error!(
                        schedule_id = schedule.id,
                        user = %schedule.user_id,
                        error = %e,
                        "❌ マクロ定期実行に失敗"
                    );
                }
            }
        },
    )
    .await;
    Ok(())
}

/// 予定の時刻を過ぎているか。マクロは結果を残す作業なので、遅れても実行する（さかのぼる上限は無い）。
fn is_due(schedule: &DueSchedule, now: &ZonedDateTime) -> bool {
    let Some(from) = db_to_local(&schedule.due_from) else {
        tracing::warn!(
            schedule_id = schedule.id,
            "⚠️ マクロスケジュールの基準時刻を解釈できずスキップ"
        );
        return false;
    };
    cron_util::latest_due(&schedule.cron_expression, &from, now, None).is_some()
}

/// 1 件の due スケジュールを実行する（開始の記録 → マクロ取得 → 実行 → 確定 → 通知）。
async fn execute(
    ctx: &ServiceContext,
    schedule: &DueSchedule,
    started_at: String,
) -> Result<(), DbError> {
    let repo = PlaybookRepo::new(&ctx.db);
    let Some(run_id) = repo.start_run(ctx.cross, schedule, started_at).await? else {
        return Ok(());
    };
    tracing::info!(
        playbook = %schedule.playbook_name,
        user = %schedule.user_id,
        "▶️ マクロ定期実行開始"
    );

    let user_id = UserId::new(schedule.user_id.clone());
    let bot_id = BotId::new(schedule.bot_id.clone());
    let scope = UserScope::new(user_id.clone(), bot_id.clone());

    // 対象マクロを取得（Node `findPlaybooks(...).find(name)`）。未検出は failed を記録する。
    let Some(playbook) = repo.get(&scope, schedule.playbook_name.clone()).await? else {
        repo.record_run_finish(
            ctx.cross,
            run_id,
            "failed",
            format!(
                "マクロ「{}」が見つかりませんでした。",
                schedule.playbook_name
            ),
        )
        .await?;
        return Ok(());
    };

    // Node prompt と厳密一致（マクロ名にはタイトル・本文に steps）。
    let prompt = format!(
        "【定期実行】以下のマクロ（手順書）を実行してください。\n\nマクロ名: {}\n---\n{}",
        playbook.title, playbook.steps
    );

    match ctx
        .playbook_runner
        .run_secretary(&bot_id, &user_id, prompt)
        .await
    {
        Ok(text) => {
            repo.record_run_finish(ctx.cross, run_id, "success", text.clone())
                .await?;
            // Node: `📋 マクロ「**{title}**」の定期実行が完了しました。\n\n{text.slice(0,1700)}`。
            let content = format!(
                "📋 マクロ「**{}**」の定期実行が完了しました。\n\n{}",
                playbook.title,
                truncate_chars(&text, 1700)
            );
            notify(ctx, &user_id, &bot_id, content).await;
            tracing::info!(playbook = %schedule.playbook_name, "✅ マクロ定期実行完了");
        }
        Err(err) => {
            repo.record_run_finish(ctx.cross, run_id, "failed", err.clone())
                .await?;
            // Node: `⚠️ マクロ「{playbook_name}」の定期実行に失敗しました: {err.slice(0,500)}`。
            let content = format!(
                "⚠️ マクロ「{}」の定期実行に失敗しました: {}",
                schedule.playbook_name,
                truncate_chars(&err, 500)
            );
            notify(ctx, &user_id, &bot_id, content).await;
            tracing::error!(playbook = %schedule.playbook_name, error = %err, "❌ マクロ定期実行失敗");
        }
    }
    Ok(())
}

/// 実行結果をユーザーへ通知する（既定送信先＝DM・Node `sendToUser(userId, {content}, undefined, botId)`）。
async fn notify(ctx: &ServiceContext, user_id: &UserId, bot_id: &BotId, content: String) {
    let notification = Notification::text(user_id.clone(), bot_id.clone(), content);
    if !ctx.notifier.send(notification).await {
        tracing::warn!(user = %user_id, "⚠️ マクロ定期実行結果の通知に失敗（run は記録済み）");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use yuuka_core::{BotId, UserId};
    use yuuka_web::Db;

    use super::*;
    use crate::test_support::{ctx_full, RecordingNotifier};
    use crate::turn::PlaybookRunner;

    /// 呼び出しプロンプトを記録し、指定の結果を返す fake ランナー。
    struct FakeRunner {
        reply: Result<String, String>,
        calls: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl PlaybookRunner for FakeRunner {
        async fn run_secretary(
            &self,
            _bot_id: &BotId,
            _user_id: &UserId,
            prompt: String,
        ) -> Result<String, String> {
            self.calls.lock().unwrap().push(prompt);
            self.reply.clone()
        }
    }

    /// 空ファイル→マイグレーションで全表を作り、user + playbook + 有効スケジュールを仕込む。
    ///
    /// `enabled`/`with_playbook` で「無効スケジュール」「マクロ未検出」ケースを作れる。
    fn seed(enabled: bool, with_playbook: bool) -> (Db, yuuka_test_support::TestDb) {
        let (db, test_db) = crate::test_support::seeded_db(&["u"]);
        let conn = test_db.conn();
        if with_playbook {
            conn.execute(
                "INSERT INTO playbooks \
                   (user_id, bot_id, name, title, keywords, description, steps, created_at, updated_at) \
                 VALUES ('u','system_default','morning','朝のルーティン','[]','','手順1\n手順2', \
                         datetime('now','localtime'), datetime('now','localtime'))",
                [],
            )
            .unwrap();
        }
        // created_at を過去にし、last_run_at NULL＝初回 tick で due になるようにする。
        conn.execute(
            "INSERT INTO playbook_schedules \
               (user_id, bot_id, playbook_name, cron_expression, description, enabled, created_at, updated_at) \
             VALUES ('u','system_default','morning','* * * * *','', ?1, '2020-01-01 00:00:00', \
                     datetime('now','localtime'))",
            rusqlite::params![i64::from(enabled)],
        )
        .unwrap();
        (db, test_db)
    }

    async fn run_status_and_output(db: &Db) -> Option<(String, String)> {
        db.read
            .read(|conn| {
                conn.query_row(
                    "SELECT status, output FROM playbook_runs WHERE user_id = 'u'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(yuuka_db::map_sqlite)
            })
            .await
            .ok()
    }

    async fn run_count(db: &Db) -> i64 {
        db.read
            .read(|conn| {
                conn.query_row("SELECT COUNT(*) FROM playbook_runs", [], |r| r.get(0))
                    .map_err(yuuka_db::map_sqlite)
            })
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn due_schedule_runs_records_notifies_and_is_idempotent() {
        let (db, _dir) = seed(true, true);
        let notifier = Arc::new(RecordingNotifier::new(true));
        let runner = Arc::new(FakeRunner {
            reply: Ok("実行結果です".to_owned()),
            calls: Mutex::new(Vec::new()),
        });
        let ctx = ctx_full(db.clone(), notifier.clone(), runner.clone());

        PlaybookScheduleService.tick(&ctx).await;

        // 成功 run が 1 件・output は runner の返した本文。
        let (status, output) = run_status_and_output(&db).await.expect("run row");
        assert_eq!(status, "success");
        assert_eq!(output, "実行結果です");

        // 前回の実行として記録されている。
        let last: Option<String> = db
            .read
            .read(|conn| {
                conn.query_row(
                    "SELECT last_run_at FROM playbook_schedules WHERE user_id = 'u'",
                    [],
                    |r| r.get(0),
                )
                .map_err(yuuka_db::map_sqlite)
            })
            .await
            .unwrap();
        assert!(last.is_some());

        // 通知 1 件・📋 完了文（タイトル入り）。
        {
            let sent = notifier.sent.lock().unwrap();
            assert_eq!(sent.len(), 1);
            assert!(sent[0]
                .content
                .contains("📋 マクロ「**朝のルーティン**」の定期実行が完了しました"));
            assert!(sent[0].content.contains("実行結果です"));
        }

        // プロンプトが Node と同形（【定期実行】+ タイトル + steps）。
        {
            let calls = runner.calls.lock().unwrap();
            assert_eq!(calls.len(), 1);
            assert!(calls[0].starts_with("【定期実行】以下のマクロ（手順書）を実行してください。"));
            assert!(calls[0].contains("マクロ名: 朝のルーティン"));
            assert!(calls[0].contains("手順1\n手順2"));
        }

        // 冪等性: 同一分内の 2 回目 tick では起点が進んでいるので再実行しない。
        PlaybookScheduleService.tick(&ctx).await;
        assert_eq!(run_count(&db).await, 1);
    }

    #[tokio::test]
    async fn runner_error_records_failed_and_warns() {
        let (db, _dir) = seed(true, true);
        let notifier = Arc::new(RecordingNotifier::new(true));
        let runner = Arc::new(FakeRunner {
            reply: Err("Gemini 障害".to_owned()),
            calls: Mutex::new(Vec::new()),
        });
        let ctx = ctx_full(db.clone(), notifier.clone(), runner);

        PlaybookScheduleService.tick(&ctx).await;

        let (status, output) = run_status_and_output(&db).await.expect("run row");
        assert_eq!(status, "failed");
        assert_eq!(output, "Gemini 障害");
        let sent = notifier.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert!(sent[0]
            .content
            .contains("⚠️ マクロ「morning」の定期実行に失敗しました"));
    }

    #[tokio::test]
    async fn missing_playbook_records_failed_without_running() {
        let (db, _dir) = seed(true, false);
        let notifier = Arc::new(RecordingNotifier::new(true));
        let runner = Arc::new(FakeRunner {
            reply: Ok("should not run".to_owned()),
            calls: Mutex::new(Vec::new()),
        });
        let ctx = ctx_full(db.clone(), notifier, runner.clone());

        PlaybookScheduleService.tick(&ctx).await;

        let (status, output) = run_status_and_output(&db).await.expect("run row");
        assert_eq!(status, "failed");
        assert!(output.contains("マクロ「morning」が見つかりませんでした。"));
        // ランナーは呼ばれない。
        assert_eq!(runner.calls.lock().unwrap().len(), 0);
        // 見つからなくても、同じ予定を毎分やり直さない。
        PlaybookScheduleService.tick(&ctx).await;
        assert_eq!(run_count(&db).await, 1);
    }

    /// 毎回 panic するランナー。
    struct PanickingRunner;

    #[async_trait]
    impl PlaybookRunner for PanickingRunner {
        async fn run_secretary(
            &self,
            _bot_id: &BotId,
            _user_id: &UserId,
            prompt: String,
        ) -> Result<String, String> {
            Ok(prompt.strip_prefix("必ず失敗する").unwrap().to_owned())
        }
    }

    #[tokio::test]
    async fn a_crashing_macro_is_not_retried_every_minute() {
        let (db, _dir) = seed(true, true);
        let notifier = Arc::new(RecordingNotifier::new(true));
        let ctx = ctx_full(db.clone(), notifier, Arc::new(PanickingRunner));
        let now = ZonedDateTime::now();
        process_due_schedules(&ctx, &now).await.unwrap();
        process_due_schedules(&ctx, &now).await.unwrap();
        assert_eq!(run_count(&db).await, 1);
    }

    #[tokio::test]
    async fn disabled_schedule_is_not_run() {
        let (db, _dir) = seed(false, true);
        let notifier = Arc::new(RecordingNotifier::new(true));
        let runner = Arc::new(FakeRunner {
            reply: Ok("x".to_owned()),
            calls: Mutex::new(Vec::new()),
        });
        let ctx = ctx_full(db.clone(), notifier, runner);

        PlaybookScheduleService.tick(&ctx).await;
        assert_eq!(run_count(&db).await, 0);
    }
}
