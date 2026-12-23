//! Google の連携が切れたことを、アカウントの利用者本人へ 1 回だけ知らせる（issue #365）。
//!
//! 切れたことの記録と「1 回だけ」の判定は [`yuuka_google::reauth`] が DB に持つ。`yuuka-google` は通知の仕組みを
//! 知らないので、両者を知る supervisor で定期処理にする（[`crate::mail`] と同じ規律）。

use std::sync::Arc;

use async_trait::async_trait;
use jiff::ZonedDateTime;
use yuuka_core::{BotId, CrossUserAccess, DbError, EmbedPart, UserId};
use yuuka_google::reauth::{self, ReauthNotice};
use yuuka_services::{CronService, Notification, Notifier, NotifyTarget, Schedule, ServiceContext};
use yuuka_web::Db;

/// 通知の色（注意）。
const COLOR_NOTICE: u32 = 0x00f5_9e0b;

/// 連携切れの通知を送る cron サービス。
pub struct GoogleReauthNoticeService;

#[async_trait]
impl CronService for GoogleReauthNoticeService {
    fn name(&self) -> &'static str {
        "google_reauth_notice"
    }

    fn schedule(&self) -> Schedule {
        Schedule::EveryMinute
    }

    async fn tick(&self, ctx: &ServiceContext) {
        if let Err(e) =
            send_due_notices(&ctx.db, &ctx.notifier, ctx.cross, &ZonedDateTime::now()).await
        {
            tracing::error!(error = %e, "Google の連携切れの通知を処理できませんでした");
        }
    }
}

/// まだ知らせていない連携切れを、本人へ送る。
async fn send_due_notices(
    db: &Db,
    notifier: &Arc<dyn Notifier>,
    cross: CrossUserAccess,
    now: &ZonedDateTime,
) -> Result<(), DbError> {
    for notice in reauth::due_notices(db, cross, now).await? {
        // 送る前に「送信中」にする。途中でサーバーが落ちても、次の起動で二重に送らない。
        if !reauth::start_notice(db, notice.account_id).await? {
            continue;
        }
        // メールアドレスを含むので、既定の送信先がサーバーのチャンネルでも、そこへは出さず本人へ送る。
        let notification = Notification::embed(
            UserId::new(notice.user_id.as_str()),
            BotId::new(notice.bot_id.as_str()),
            notice_embed(&notice),
        )
        .with_target(NotifyTarget::Dm);
        let delivered = notifier.send(notification).await;
        reauth::finish_notice(db, notice.account_id, delivered, now).await?;
    }
    Ok(())
}

fn notice_embed(notice: &ReauthNotice) -> EmbedPart {
    let account = notice
        .email
        .as_deref()
        .map(|email| format!("（{email}）"))
        .unwrap_or_default();
    EmbedPart {
        title: Some("🔌 Google の連携が切れました".to_owned()),
        description: Some(format!(
            "Google アカウント{account}に接続できなくなりました。連携し直すまで、次の機能は止まります。\n\
             ・Google カレンダーとの同期\n\
             ・Google Drive へのバックアップ\n\
             ・メールの要約\n\n\
             管理画面の「連携サービス」→「外部アカウント連携」にある「連携し直す」から、\
             同じ Google アカウントを選んで許可してください。"
        )),
        color: COLOR_NOTICE,
        fields: Vec::new(),
        footer: None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use yuuka_test_support::TestDb;

    /// 送った通知を覚える通知先。`works` が false のあいだは届かない。
    struct Recorder {
        works: AtomicBool,
        sent: Mutex<Vec<Notification>>,
    }

    #[async_trait]
    impl Notifier for Recorder {
        async fn send(&self, notification: Notification) -> bool {
            let works = self.works.load(Ordering::SeqCst);
            if works {
                self.sent.lock().unwrap().push(notification);
            }
            works
        }
    }

    fn at(mins: i64) -> ZonedDateTime {
        "2026-12-24T09:00:00+09:00[Asia/Tokyo]"
            .parse::<ZonedDateTime>()
            .unwrap()
            .checked_add(jiff::SignedDuration::from_mins(mins))
            .unwrap()
    }

    /// 1 つのアカウントを 2 つの Bot が使い、その連携が切れている状態。
    fn broken_account() -> TestDb {
        let db = TestDb::migrated();
        db.exec(
            "INSERT INTO users (id, username, salt) VALUES ('u1', 'u1', 'x');
             INSERT INTO bots (id, user_id, name) VALUES ('b1', 'u1', 'A'), ('b2', 'u1', 'B');
             INSERT INTO user_google_accounts
               (id, user_id, email, refresh_token_encrypted, refresh_token_iv, refresh_token_tag, is_primary)
               VALUES (1, 'u1', 'me@example.com', 'x', 'x', 'x', 1);
             INSERT INTO bot_google_account (bot_id, google_account_id) VALUES ('b1', 1), ('b2', 1);
             INSERT INTO google_account_reauth (account_id, detected_at, checked_at)
               VALUES (1, '2026-12-24 09:00:00', '2026-12-24 09:00:00');",
        );
        db
    }

    #[tokio::test]
    async fn the_owner_is_told_once_even_when_several_bots_share_the_account() {
        let db = broken_account();
        let recorder = Arc::new(Recorder {
            works: AtomicBool::new(false),
            sent: Mutex::new(Vec::new()),
        });
        let notifier: Arc<dyn Notifier> = recorder.clone();
        let cross = CrossUserAccess::for_scheduled_task();

        // 届かなかった通知は、間を空けて送り直す。
        send_due_notices(&db, &notifier, cross, &at(0))
            .await
            .unwrap();
        recorder.works.store(true, Ordering::SeqCst);
        send_due_notices(&db, &notifier, cross, &at(0))
            .await
            .unwrap();
        assert!(recorder.sent.lock().unwrap().is_empty());

        // 届いたら、その後は送らない（状態は DB にあるので、再起動しても同じ）。
        for mins in [1, 2, 60, 60 * 48] {
            send_due_notices(&db, &notifier, cross, &at(mins))
                .await
                .unwrap();
        }
        let sent = recorder.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].user_id.as_str(), "u1");
        assert_eq!(sent[0].target, NotifyTarget::Dm);
        let text = sent[0].embeds[0].description.as_deref().unwrap();
        assert!(text.contains("me@example.com"));
        assert!(text.contains("外部アカウント連携"));
    }
}
