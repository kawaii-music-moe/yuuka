//! 定期報告の定時配信サービス（旧 朝報 `briefingService.ts`・日報/週報 `reportService.ts` の統合）。
//!
//! 毎分発火し、有効な全ユーザーの定期報告（`periodic_reports`）を走査して、`schedule_cron` の予定が
//! `due_from` より後に来ているものを [`yuuka_briefing::build_report_embed`] で生成して配信する
//! （判定は [`cron_util::latest_due`]・並行の処理は [`for_each_user`]。マクロの定期実行と共通）。
//!
//! ## 取りこぼしと二重配信
//! 「今の分に一致するか」では決めない。前の処理が 1 分を超えると、間の分の報告を失うため。過ぎた予定は
//! [`MAX_LATE`] までさかのぼり、いくつあっても 1 回にまとめる。`due_from` は配信を始める前に進めるので、
//! 途中で失敗した報告を毎分送り直すことも、再起動の後に同じ報告を送ることも無い。
//!
//! ## 配信先
//! 設定のチャンネル指定は、非公開の内容（タスク・予定・支払い予定・家計）を含まないときだけ使う。
//! それ以外は登録した本人への DM（[`yuuka_briefing::ReportSettings::channel_target`]）。

use async_trait::async_trait;
use jiff::{SignedDuration, ZonedDateTime};
use yuuka_briefing::{
    build_report_embed, init_due_from, list_enabled_reports, start_report, PeriodicReport,
};
use yuuka_core::aux_text::AuxTextGenerator;
use yuuka_core::datetime::{db_to_local, local_to_db, local_to_db_after};
use yuuka_core::{cron_util, BotId, DbError, UserId};
use yuuka_web::Db;

use crate::context::ServiceContext;
use crate::notifier::{Notification, Notifier, NotifyTarget};
use crate::per_user::for_each_user;
use crate::schedule::{CronService, Schedule};

/// 予定の時刻をこれより長く過ぎた報告は配信しない（サーバーが長く止まっていたとき、朝の報告を昼に送らない）。
const MAX_LATE: SignedDuration = SignedDuration::from_hours(1);

/// 定期報告の定時配信サービス。
pub struct PeriodicReportService;

#[async_trait]
impl CronService for PeriodicReportService {
    fn name(&self) -> &'static str {
        "periodic_report"
    }

    fn schedule(&self) -> Schedule {
        Schedule::EveryMinute
    }

    fn run_on_start(&self) -> bool {
        // 起動した直後は、配信先（Discord など）の準備が済んでいないことがある。止まっていた間の分は、
        // 次の分の tick が配信する。
        false
    }

    async fn tick(&self, ctx: &ServiceContext) {
        if let Err(e) = process_due_reports(ctx, &ZonedDateTime::now()).await {
            tracing::error!(error = %e, "❌ 定期報告の走査でエラー");
        }
    }
}

/// 有効な定期報告を走査し、予定の時刻を過ぎたものを配信する。
async fn process_due_reports(ctx: &ServiceContext, now: &ZonedDateTime) -> Result<(), DbError> {
    // 前の分から数え始める（今の分の予定は配信し、それより前は配信済みとみなす）。
    init_due_from(&ctx.db, ctx.cross, local_to_db_after(now, -1)).await?;
    let due: Vec<(PeriodicReport, ZonedDateTime)> = list_enabled_reports(&ctx.db, ctx.cross)
        .await?
        .into_iter()
        .filter_map(|(report, due_from)| {
            let from = db_to_local(&due_from)?;
            let at =
                cron_util::latest_due(&report.settings.schedule_cron, &from, now, Some(MAX_LATE))?;
            Some((report, at))
        })
        .collect();

    let (ctx, started_at) = (ctx.clone(), local_to_db(now));
    for_each_user(
        "定期報告",
        due,
        |(report, _)| report.user_id.as_str(),
        move |(report, at)| {
            let (ctx, started_at) = (ctx.clone(), started_at.clone());
            async move {
                if let Err(e) = deliver_due(&ctx, &report, at, started_at).await {
                    tracing::error!(user = %report.user_id, report = report.id, error = %e,
                        "❌ 定期報告の配信に失敗");
                }
            }
        },
    )
    .await;
    Ok(())
}

/// 予定の時刻を過ぎた 1 件を配信する。
async fn deliver_due(
    ctx: &ServiceContext,
    report: &PeriodicReport,
    at: ZonedDateTime,
    started_at: String,
) -> Result<(), DbError> {
    if !start_report(&ctx.db, ctx.cross, report.id, started_at).await? {
        return Ok(());
    }
    tracing::info!(user = %report.user_id, report = report.id, name = %report.settings.name,
        "📋 定期報告を配信します");
    if report.bot_id == BotId::SYSTEM_DEFAULT {
        // V48 で付け替えられなかった行（自分の Bot が無い・同名がある）。お知らせは案内役のチャット
        // （PWA・Android では表示しない）に残るため、気付けるよう警告しておく。
        tracing::warn!(user = %report.user_id, report = report.id, name = %report.settings.name,
            "⚠️ 案内役の定期報告です。アプリのチャットには表示されないので、ふだん使う Bot へ付け替えてください");
    }
    let (notifier, aux_text) = (ctx.notifier.as_ref(), ctx.aux_text.as_ref());
    deliver(&ctx.db, notifier, aux_text, report, at).await?;
    Ok(())
}

/// 1 件の定期報告を `at` 時点の内容で生成して、配信先へ送る。送信できたら `true`。
///
/// 定時配信では、遅れて配信しても期間がずれないよう、`at` に予定の時刻を渡す。
///
/// 定時配信（[`deliver_due`]）とテスト配信（[`crate::delivery::NotifierDeliveryRunner`]）の
/// 共通経路。`report` の `user_id`/`bot_id` のデータだけを集め、その本人（または設定のチャンネル）へ送る。
pub(crate) async fn deliver(
    db: &Db,
    notifier: &dyn Notifier,
    aux_text: &dyn AuxTextGenerator,
    report: &PeriodicReport,
    at: ZonedDateTime,
) -> Result<bool, DbError> {
    let embed = build_report_embed(db, aux_text, report, at).await?;
    let target = match report.settings.channel_target() {
        Some(id) => NotifyTarget::Channel(id.to_owned()),
        None => NotifyTarget::Dm,
    };
    let notification = Notification::embed(
        UserId::new(report.user_id.clone()),
        BotId::new(report.bot_id.clone()),
        embed,
    )
    .with_target(target);

    // 配信不可（Discord 未配線 = NullNotifier / クライアント無し）は false。送り直しはしない。
    let sent = notifier.send(notification).await;
    if !sent {
        tracing::warn!(user = %report.user_id, report = report.id,
            "⚠️ 定期報告の通知に失敗（配信先未配線などで未送信）");
    }
    Ok(sent)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use jiff::tz::TimeZone;
    use rusqlite::params;
    use yuuka_db::map_sqlite;
    use yuuka_web::Db;

    use super::*;
    use crate::test_support::{ctx_with, seeded_db, RecordingNotifier};

    /// 毎年 1/1 の式。前回〜次回が 1 年にまたがるため、「今」の前後に入れた行は必ず期間内になる。
    const YEARLY: &str = "0 0 1 1 *";

    /// 利用者 u と、指定の定期報告 1 件を入れた DB を作る（チャンネル指定は保存時の検証を通さず直接入れる）。
    async fn seed(
        enabled: bool,
        cron: &'static str,
        sections: &'static str,
        target: Option<&'static str>,
    ) -> (Db, yuuka_test_support::TestDb) {
        let (db, dir) = seeded_db(&["u", "other"]);
        db.writer
            .execute(move |conn| {
                conn.execute(
                    "INSERT INTO periodic_reports \
                       (user_id, bot_id, name, enabled, schedule_cron, target_type, target_id, sections) \
                     VALUES ('u', 'system_default', '日報', ?1, ?2, ?3, ?4, ?5)",
                    params![
                        i64::from(enabled),
                        cron,
                        if target.is_some() { "channel" } else { "dm" },
                        target,
                        sections,
                    ],
                )
                .map_err(map_sqlite)?;
                Ok(())
            })
            .await
            .unwrap();
        (db, dir)
    }

    async fn only_report(db: &Db) -> PeriodicReport {
        yuuka_briefing::list_reports(db, "u", "system_default")
            .await
            .unwrap()
            .remove(0)
    }

    /// 2026-07-08 の時刻（テストごとに「今」を決める）。
    fn at(hour: i8, minute: i8) -> ZonedDateTime {
        jiff::civil::date(2026, 7, 8)
            .at(hour, minute, 0, 0)
            .to_zoned_datetime(TimeZone::system())
            .unwrap()
    }

    async fn exec(db: &Db, sql: &'static str) {
        db.writer
            .execute(move |conn| {
                conn.execute_batch(sql).map_err(map_sqlite)?;
                Ok(())
            })
            .await
            .unwrap();
    }

    const ALL_ACTIVITY: &str = r#"["tasks","schedules","payments","finance","topics"]"#;

    #[tokio::test]
    async fn due_report_delivers_embed_to_dm() {
        // "* * * * *" は常に現在分にマッチ → 配信される。
        let (db, _dir) = seed(true, "* * * * *", ALL_ACTIVITY, None).await;
        let notifier = Arc::new(RecordingNotifier::new(true));
        let ctx = ctx_with(db, notifier.clone());

        PeriodicReportService.tick(&ctx).await;

        let sent = notifier.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].target, NotifyTarget::Dm);
        assert!(sent[0].content.is_empty());
        let embed = &sent[0].embeds[0];
        assert!(embed
            .title
            .as_deref()
            .is_some_and(|title| title.starts_with("📋 日報 ")));
        assert_eq!(embed.color, yuuka_briefing::REPORT_COLOR);
        assert_eq!(embed.footer.as_deref(), Some("Yuuka レポート（生データ）"));
        // 集計元が空でも生データ本文（完了/持ち越し/収支）は出る。
        let body = embed.description.as_deref().unwrap_or_default();
        assert!(body.contains("✅ 完了タスク: 0件"), "{body}");
        assert!(body.contains("💰 収支: 収入 ¥0 / 支出 ¥0"), "{body}");
        let fields: Vec<(&str, &str)> = embed
            .fields
            .iter()
            .map(|f| (f.name.as_str(), f.value.as_str()))
            .collect();
        assert_eq!(
            fields,
            [
                ("✅ 完了", "0件"),
                ("📌 持ち越し", "0件"),
                ("💰 収支", "+¥0 / -¥0")
            ]
        );
        assert!(embed.fields.iter().all(|field| field.inline));
    }

    #[tokio::test]
    async fn channel_is_used_only_without_private_sections() {
        // 会話トピックだけならチャンネルへ。
        let (db, _dir) = seed(true, "* * * * *", r#"["topics"]"#, Some("chan-1")).await;
        let notifier = Arc::new(RecordingNotifier::new(true));
        PeriodicReportService
            .tick(&ctx_with(db, notifier.clone()))
            .await;
        assert_eq!(
            notifier.sent.lock().unwrap()[0].target,
            NotifyTarget::Channel("chan-1".to_owned())
        );

        // 非公開の内容を含む行がチャンネル指定で残っていても DM に送る。
        let (db, _dir) = seed(true, "* * * * *", r#"["tasks"]"#, Some("chan-1")).await;
        let notifier = Arc::new(RecordingNotifier::new(true));
        PeriodicReportService
            .tick(&ctx_with(db, notifier.clone()))
            .await;
        assert_eq!(notifier.sent.lock().unwrap()[0].target, NotifyTarget::Dm);
    }

    #[tokio::test]
    async fn non_due_and_disabled_reports_are_not_delivered() {
        let now = jiff::ZonedDateTime::now();
        let is_new_year_midnight =
            now.month() == 1 && now.day() == 1 && now.hour() == 0 && now.minute() == 0;
        if !is_new_year_midnight {
            // 現在分に一致しない cron（元日 0:00 のみ）は配信されない。
            let (db, _dir) = seed(true, YEARLY, ALL_ACTIVITY, None).await;
            let notifier = Arc::new(RecordingNotifier::new(true));
            PeriodicReportService
                .tick(&ctx_with(db, notifier.clone()))
                .await;
            assert_eq!(notifier.count(), 0);
        }
        let (db, _dir) = seed(false, "* * * * *", ALL_ACTIVITY, None).await;
        let notifier = Arc::new(RecordingNotifier::new(true));
        PeriodicReportService
            .tick(&ctx_with(db, notifier.clone()))
            .await;
        assert_eq!(notifier.count(), 0);
    }

    #[tokio::test]
    async fn aggregates_period_activity_into_raw_body() {
        let (db, _dir) = seed(true, YEARLY, ALL_ACTIVITY, None).await;
        exec(
            &db,
            "INSERT INTO todos (user_id, bot_id, title, status, updated_at) \
               VALUES ('u','system_default','買い物','done', datetime('now','localtime'));\
             INSERT INTO todos (user_id, bot_id, title, status, due_date) \
               VALUES ('u','system_default','レポート提出','open', date('now','localtime'));\
             INSERT INTO schedules (user_id, bot_id, title, start_at) \
               VALUES ('u','system_default','会議', datetime('now','localtime','+1 hour'));\
             INSERT INTO schedules (user_id, bot_id, title, start_at) \
               VALUES ('u','system_default','終わった会議', datetime('now','localtime','-1 hour'));\
             INSERT INTO planned_payments (user_id, bot_id, title, amount, category, due_date, status) \
               VALUES ('u','system_default','家賃',80000,'housing', date('now','localtime'),'pending');\
             INSERT INTO planned_payments (user_id, bot_id, title, amount, category, due_date, status) \
               VALUES ('u','other_bot','別Botのサブスク',980,'other', date('now','localtime'),'pending');\
             INSERT INTO expenses (user_id, bot_id, type, amount, category, date) \
               VALUES ('u','system_default','income',300000,'salary', date('now','localtime'));\
             INSERT INTO expenses (user_id, bot_id, type, amount, category, date) \
               VALUES ('u','system_default','expense',1500,'food', date('now','localtime'));",
        )
        .await;
        let report = only_report(&db).await;
        let notifier = RecordingNotifier::new(true);
        assert!(deliver(
            &db,
            &notifier,
            &yuuka_core::aux_text::NullAuxTextGenerator,
            &report,
            ZonedDateTime::now(),
        )
        .await
        .unwrap());

        let sent = notifier.sent.lock().unwrap();
        let body = sent[0].embeds[0].description.as_deref().unwrap_or_default();
        for expected in [
            "✅ 完了タスク: 1件",
            "  ・買い物",
            "📌 持ち越しタスク: 1件",
            "  ・レポート提出",
            "📅 これからの予定: 1件",
            "  ・会議",
            "💳 支払い予定:",
            "  ・家賃 ¥80,000 [未払い]",
            "💰 収支: 収入 ¥300,000 / 支出 ¥1,500",
        ] {
            assert!(body.contains(expected), "missing {expected}: {body}");
        }
        // 過ぎた予定・別 Bot の支払い予定は載せない。
        assert!(!body.contains("終わった会議"), "{body}");
        assert!(!body.contains("別Botのサブスク"), "{body}");
    }

    #[derive(Default)]
    struct RecordingGenerator {
        response: Option<String>,
        calls: std::sync::Mutex<Vec<(String, String)>>,
    }

    #[async_trait]
    impl AuxTextGenerator for RecordingGenerator {
        async fn generate_aux_text(&self, user_id: &str, prompt: &str) -> Option<String> {
            self.calls
                .lock()
                .unwrap()
                .push((user_id.to_owned(), prompt.to_owned()));
            self.response.clone()
        }
    }

    #[tokio::test]
    async fn summary_is_used_by_scheduled_and_manual_delivery() {
        use yuuka_briefing::DeliveryRunner;
        let (db, _dir) = seed(true, "* * * * *", ALL_ACTIVITY, None).await;
        let generator = Arc::new(RecordingGenerator {
            response: Some("  今週のまとめ。\n".to_owned()),
            ..Default::default()
        });
        let notifier = Arc::new(RecordingNotifier::new(true));
        let ctx = ctx_with(db.clone(), notifier.clone()).with_aux_text(generator.clone());
        PeriodicReportService.tick(&ctx).await;
        let report = only_report(&db).await;
        let runner = crate::NotifierDeliveryRunner::new(db, notifier.clone())
            .with_aux_text(generator.clone());
        assert!(runner.run_report("u", "system_default", report.id).await);

        let calls = generator.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        for (user, prompt) in calls.iter() {
            assert_eq!(user, "u");
            for expected in [
                "以下は定期報告「日報」",
                "800文字以内",
                "構成: 1)タスクの進捗 2)予定・支払いのトピック 3)家計サマリ \
                 4)主な会話トピック（プライバシーに配慮し詳細は省く） 5)ひとことコメント。サマリ本文のみ",
            ] {
                assert!(prompt.contains(expected), "missing {expected}: {prompt}");
            }
        }
        let sent = notifier.sent.lock().unwrap();
        assert_eq!(sent.len(), 2);
        for notification in sent.iter() {
            let embed = &notification.embeds[0];
            assert_eq!(embed.description.as_deref(), Some("今週のまとめ。"));
            assert_eq!(embed.footer.as_deref(), Some("Yuuka 自動生成レポート"));
        }
    }

    #[tokio::test]
    async fn prompt_contains_only_selected_and_scoped_material() {
        // タスクと予定だけを選ぶと、家計・支払い・会話は本文・フィールド・要約素材のどれにも載らない。
        let (db, _dir) = seed(true, YEARLY, r#"["schedules","tasks"]"#, None).await;
        exec(
            &db,
            r#"INSERT INTO todos (user_id, bot_id, title, status, tags, updated_at)
                VALUES ('u','system_default','完了資料','done','["仕事"]',datetime('now','localtime'));
               INSERT INTO todos (user_id, bot_id, title, status, due_date, priority)
                VALUES ('u','system_default','提出資料','open',date('now','localtime'),'high');
               INSERT INTO todos (user_id, bot_id, title, status, updated_at)
                VALUES ('other','system_default','別ユーザーのタスク','done',datetime('now','localtime'));
               INSERT INTO schedules (user_id, bot_id, title, start_at)
                VALUES ('u','system_default','面談',datetime('now','localtime','+1 hour'));
               INSERT INTO planned_payments (user_id, bot_id, title, amount, category, due_date)
                VALUES ('u','system_default','家賃',80000,'housing',date('now','localtime'));
               INSERT INTO expenses (user_id, bot_id, amount, category, date)
                VALUES ('u','system_default',1500,'食費',date('now','localtime'));
               INSERT INTO message_logs (user_id, bot_id, role, content, created_at)
                VALUES ('u','system_default','user','旅行の相談',datetime('now','localtime'));"#,
        )
        .await;
        let report = only_report(&db).await;
        let notifier = RecordingNotifier::new(true);
        let generator = RecordingGenerator::default();
        deliver(&db, &notifier, &generator, &report, ZonedDateTime::now())
            .await
            .unwrap();

        let sent = notifier.sent.lock().unwrap();
        let embed = &sent[0].embeds[0];
        let body = embed.description.as_deref().unwrap_or_default();
        assert!(body.contains("  ・完了資料"), "{body}");
        assert!(body.contains("  ・面談"), "{body}");
        assert!(
            !body.contains("家賃") && !body.contains("💰 収支"),
            "{body}"
        );
        let names: Vec<&str> = embed.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["✅ 完了", "📌 持ち越し"]);

        let calls = generator.calls.lock().unwrap();
        let prompt = &calls[0].1;
        for expected in [
            "構成: 1)タスクの進捗 2)予定のトピック 3)ひとことコメント。",
            "構成に無い内容には触れないでください。",
            "完了資料 [仕事]",
            "提出資料（期限:",
            "優先度: high",
            "面談",
        ] {
            assert!(prompt.contains(expected), "missing {expected}: {prompt}");
        }
        for excluded in [
            "家賃",
            "食費",
            "家計",
            "旅行の相談",
            "会話トピック",
            "別ユーザーのタスク",
        ] {
            assert!(!prompt.contains(excluded), "{excluded}: {prompt}");
        }
    }

    #[tokio::test]
    async fn conversation_samples_are_scoped_and_bounded() {
        let (db, _dir) = seed(true, YEARLY, r#"["topics"]"#, None).await;
        db.writer.execute(|conn| {
            let insert = |user: &str, bot: &str, guild: Option<&str>, role: &str, content: &str, date: &str| {
                conn.execute("INSERT INTO message_logs (user_id, bot_id, guild_id, role, content, created_at) VALUES (?1,?2,?3,?4,?5,?6)", params![user, bot, guild, role, content, date]).map_err(map_sqlite)
            };
            let now = local_to_db(&ZonedDateTime::now());
            // 40件窓から落ちる発言。
            insert("u", "system_default", None, "user", "古い発言", &now)?;
            for i in 0..40 {
                let role = if i % 2 == 0 { "user" } else { "assistant" };
                let content = if role == "user" { format!("抜粋{i:02}{}末尾", "あ".repeat(110)) } else { "アシスタント発言".to_owned() };
                insert("u", "system_default", None, role, &content, &now)?;
            }
            for (user, bot, guild, date, content) in [
                ("other", "system_default", None, now.as_str(), "別ユーザー発言"),
                ("u", "other", None, now.as_str(), "別Bot発言"),
                ("u", "system_default", Some("guild"), now.as_str(), "ギルド発言"),
                ("u", "system_default", None, "2000-01-01 00:00:00", "期間外発言"),
                ("u", "system_default", None, "2999-01-01 00:00:00", "未来発言"),
            ] { insert(user, bot, guild, "user", content, date)?; }
            Ok(())
        }).await.unwrap();
        let report = only_report(&db).await;
        let notifier = RecordingNotifier::new(true);
        let generator = RecordingGenerator::default();
        deliver(&db, &notifier, &generator, &report, ZonedDateTime::now())
            .await
            .unwrap();

        let calls = generator.calls.lock().unwrap();
        let prompt = &calls[0].1;
        let samples: Vec<_> = prompt.lines().filter(|s| s.starts_with("- 抜粋")).collect();
        assert_eq!(samples.len(), 20);
        assert!(samples[0].starts_with("- 抜粋38"));
        assert!(samples.iter().all(|s| s.chars().count() == 102));
        for excluded in [
            "別ユーザー発言",
            "別Bot発言",
            "ギルド発言",
            "期間外発言",
            "未来発言",
            "古い発言",
            "アシスタント発言",
            "末尾",
        ] {
            assert!(!prompt.contains(excluded), "{excluded}");
        }
        // 会話トピックだけで要約も無いときは、空でない案内文を送る。
        let embed = &notifier.sent.lock().unwrap()[0].embeds[0];
        assert_eq!(
            embed.description.as_deref(),
            Some("この期間に報告する内容はありません。")
        );
        assert!(embed.fields.is_empty());
    }

    #[tokio::test]
    async fn failed_or_empty_summary_keeps_raw_report() {
        for response in [None, Some(String::new()), Some(" \n\t ".to_owned())] {
            let (db, _dir) = seed(true, "* * * * *", ALL_ACTIVITY, None).await;
            let notifier = Arc::new(RecordingNotifier::new(true));
            let generator = Arc::new(RecordingGenerator {
                response,
                ..Default::default()
            });
            let ctx = ctx_with(db, notifier.clone()).with_aux_text(generator.clone());
            PeriodicReportService.tick(&ctx).await;
            assert_eq!(generator.calls.lock().unwrap().len(), 1);
            let sent = notifier.sent.lock().unwrap();
            assert_eq!(
                sent[0].embeds[0].footer.as_deref(),
                Some("Yuuka レポート（生データ）")
            );
        }

        // 要約素材（会話ログ）が読めなくても、生データで配信する。
        let (db, _dir) = seed(true, "* * * * *", ALL_ACTIVITY, None).await;
        exec(&db, "DROP TABLE message_logs").await;
        let notifier = Arc::new(RecordingNotifier::new(true));
        let generator = Arc::new(RecordingGenerator::default());
        let ctx = ctx_with(db, notifier.clone()).with_aux_text(generator.clone());
        PeriodicReportService.tick(&ctx).await;
        assert!(generator.calls.lock().unwrap().is_empty());
        assert_eq!(notifier.count(), 1);
    }

    #[tokio::test]
    async fn does_not_run_on_start() {
        assert!(!PeriodicReportService.run_on_start());
    }

    #[tokio::test]
    async fn a_report_missed_by_a_slow_cycle_is_delivered_once() {
        // 8:00 の処理が 8:03 までかかった間の、8:01 の報告。
        let (db, _dir) = seed(true, "1 8 * * *", ALL_ACTIVITY, None).await;
        exec(
            &db,
            "UPDATE periodic_reports SET due_from = '2026-07-08 08:00:00'",
        )
        .await;
        let notifier = Arc::new(RecordingNotifier::new(true));
        let ctx = ctx_with(db, notifier.clone());

        process_due_reports(&ctx, &at(8, 3)).await.unwrap();
        assert_eq!(notifier.count(), 1);
        // 次の分にも、翌日の予定の前にも、もう一度は送らない。
        process_due_reports(&ctx, &at(8, 4)).await.unwrap();
        process_due_reports(&ctx, &at(23, 0)).await.unwrap();
        assert_eq!(notifier.count(), 1);
    }

    #[tokio::test]
    async fn runs_missed_while_stopped_are_merged_and_bounded() {
        // 15 分おきの報告を 30 分止まってから見ても、1 回だけ。
        let (db, _dir) = seed(true, "*/15 * * * *", ALL_ACTIVITY, None).await;
        exec(
            &db,
            "UPDATE periodic_reports SET due_from = '2026-07-08 08:00:00'",
        )
        .await;
        let notifier = Arc::new(RecordingNotifier::new(true));
        let ctx = ctx_with(db, notifier.clone());
        process_due_reports(&ctx, &at(8, 32)).await.unwrap();
        assert_eq!(notifier.count(), 1);

        // 何時間も前の朝の報告は、今さら送らない。
        let (db, _dir) = seed(true, "0 8 * * *", ALL_ACTIVITY, None).await;
        exec(
            &db,
            "UPDATE periodic_reports SET due_from = '2026-07-07 08:00:00'",
        )
        .await;
        let notifier = Arc::new(RecordingNotifier::new(true));
        let ctx = ctx_with(db, notifier.clone());
        process_due_reports(&ctx, &at(11, 0)).await.unwrap();
        assert_eq!(notifier.count(), 0);
    }

    #[tokio::test]
    async fn reports_from_an_older_version_start_counting_at_the_first_cycle() {
        // 起点の無い行。更新の前（8:00）に配信した報告を、更新の後にもう一度送らない。
        let (db, _dir) = seed(true, "0,31 8 * * *", ALL_ACTIVITY, None).await;
        let notifier = Arc::new(RecordingNotifier::new(true));
        let ctx = ctx_with(db, notifier.clone());
        process_due_reports(&ctx, &at(8, 30)).await.unwrap();
        assert_eq!(notifier.count(), 0);
        process_due_reports(&ctx, &at(8, 31)).await.unwrap();
        assert_eq!(notifier.count(), 1);
    }

    /// 利用者 u の分だけ panic する通知先。
    struct PanickingNotifier(RecordingNotifier);

    #[async_trait]
    impl Notifier for PanickingNotifier {
        async fn send(&self, notification: Notification) -> bool {
            assert_ne!(notification.user_id.as_str(), "u", "この人の分だけ失敗する");
            self.0.send(notification).await
        }
    }

    #[tokio::test]
    async fn one_failing_report_does_not_stop_the_others() {
        let (db, _dir) = seed(true, "* * * * *", ALL_ACTIVITY, None).await;
        exec(
            &db,
            "INSERT INTO periodic_reports (user_id, bot_id, name, schedule_cron, sections) \
             VALUES ('other', 'system_default', '日報', '* * * * *', '[\"tasks\"]')",
        )
        .await;
        let notifier = Arc::new(PanickingNotifier(RecordingNotifier::new(true)));
        let ctx = ctx_with(db, notifier.clone());
        PeriodicReportService.tick(&ctx).await;
        assert_eq!(notifier.0.count(), 1);
    }
}
