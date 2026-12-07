//! サービスからユーザーへの通知配信ポート（現行 `src/services/notifier.ts` `sendToUser`）。
//!
//! **本 crate が所有するポート**にすることで services は discord に依存しない（DAG: `services →
//! core`）。実配信は supervisor が Discord の Messenger をこの trait へアダプトして注入する
//! （gemini `GenerateBackend` / web `AuthBackend` と同じ規律）。discord 未起動時は [`NullNotifier`]
//! が「配信不可＝ `false`」を返し、呼び出し側は現行同様に未送信として次 tick で再試行する
//! （リマインドは pending のまま・誕生日は未マークのまま）。

use std::sync::Arc;

use async_trait::async_trait;
use yuuka_core::{BotId, EmbedPart, UserId};
use yuuka_reminder::notify_target::{user_notify_target, UserNotifyTarget};
use yuuka_web::Db;

/// 送信先（現行 `NotifyTarget`）。`Default` は `ServiceContext` の notifier
/// （`DefaultTargetNotifier`）がユーザー既定送信先へ解決する。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyTarget {
    /// ユーザー設定の既定送信先（無ければ DM。現行 `sendToUser` の target 省略）。
    Default,
    /// DM（明示指定。ユーザー既定送信先は見ない・現行 `{ type: "dm" }`）。
    Dm,
    /// 明示チャンネル ID。
    Channel(String),
    /// Web の受信箱（`web_notifications`）。Discord へは送らない（docs/design/optional_discord.md §6.1）。
    Web,
    /// Android アプリの端末（端末トークン ID）。その端末だけに出し、Web の受信箱にも残す。Discord へは送らない。
    Device(i64),
}

/// 1 通の通知（現行 `NotifyPayload` の text / embeds 経路）。
#[derive(Debug, Clone)]
pub struct Notification {
    /// 宛先ユーザー。
    pub user_id: UserId,
    /// 配信元 Bot（秘書業務データの Bot 別分離・本人クライアントで届ける）。
    pub bot_id: BotId,
    /// 本文（Embed が無い場合、空なら配信しない）。
    pub content: String,
    /// provider 中立な Discord Embed。本文が空でも Embed があれば配信する。
    pub embeds: Vec<EmbedPart>,
    /// 送信先の解決方針。
    pub target: NotifyTarget,
}

impl Notification {
    /// DM/既定送信先への text 通知を作る。
    #[must_use]
    pub fn text(user_id: UserId, bot_id: BotId, content: impl Into<String>) -> Self {
        Self {
            user_id,
            bot_id,
            content: content.into(),
            embeds: Vec::new(),
            target: NotifyTarget::Default,
        }
    }

    /// DM/既定送信先への Embed 通知を作る。
    #[must_use]
    pub fn embed(user_id: UserId, bot_id: BotId, embed: EmbedPart) -> Self {
        Self {
            user_id,
            bot_id,
            content: String::new(),
            embeds: vec![embed],
            target: NotifyTarget::Default,
        }
    }

    /// 送信先を差し替える（reminder のチャンネル指定用）。
    #[must_use]
    pub fn with_target(mut self, target: NotifyTarget) -> Self {
        self.target = target;
        self
    }
}

/// ユーザー通知配信（現行 `sendToUser`）。送信成功なら `true`。
#[async_trait]
pub trait Notifier: Send + Sync {
    /// 1 通配信する。空 payload・利用可能クライアント無し・送信失敗は `false`（呼び出し側で再試行）。
    async fn send(&self, notification: Notification) -> bool;
}

/// discord 未配線時の縮退実装。配信せず `false` を返し、その旨を debug ログに残す。
///
/// 現行 notifier が「利用可能な Bot クライアントが無い → `false`」を返すのと同じ意味論。
/// これにより reminder/birthday は未送信として次 tick で再試行され、データを失わない。
pub struct NullNotifier;

#[async_trait]
impl Notifier for NullNotifier {
    async fn send(&self, notification: Notification) -> bool {
        tracing::debug!(
            user_id = %notification.user_id,
            bot_id = %notification.bot_id,
            "通知配信先（Discord）未配線のため送信をスキップ（次 tick で再試行）"
        );
        false
    }
}

/// [`NotifyTarget::Default`] をユーザー設定の既定送信先（`users.notify_target_*`）へ解決してから
/// 下位の notifier へ渡す（現行 notifier.ts `sendToUser` の送信先解決）。
///
/// [`crate::context::ServiceContext::new`] が注入された notifier をこれで包むため、各サービスは送信先を
/// 省略（[`Notification::text`]）するだけでユーザー設定に従う。設定の読み出しに失敗した場合は現行同様
/// DM へ倒し、通知自体は止めない。
pub(crate) struct DefaultTargetNotifier {
    db: Db,
    inner: Arc<dyn Notifier>,
}

impl DefaultTargetNotifier {
    /// `inner` を包む。
    #[must_use]
    pub(crate) fn new(db: Db, inner: Arc<dyn Notifier>) -> Self {
        Self { db, inner }
    }
}

#[async_trait]
impl Notifier for DefaultTargetNotifier {
    async fn send(&self, notification: Notification) -> bool {
        // 届けられた通知は Android アプリ（FCM で起こす）とチャット画面にも出す。配信に失敗した通知は
        // 呼び出し側が次 tick で再試行するので、そのたびに重ねて出さないよう、成功したときだけ積む。
        let mirror = notification.clone();
        let (delivered, device) = self.deliver(notification).await;
        if delivered {
            let body = crate::inbox::render(&mirror);
            let title = mirror
                .embeds
                .iter()
                .find_map(|e| e.title.as_deref().map(str::trim).filter(|t| !t.is_empty()))
                .unwrap_or("お知らせ");
            // その Bot のチャット画面にも残す（端末へ知らせる前に書き、通知を受けて開いたチャットに出す）。
            crate::chat_notice::store(
                &self.db,
                mirror.user_id.as_str(),
                mirror.bot_id.as_str(),
                &body,
            )
            .await;
            // 通知先が端末なら、その端末だけに出す（それ以外はつながっている端末すべて）。
            yuuka_device::DeviceHub::global().notify_device(
                mirror.user_id.as_str(),
                device,
                mirror.bot_id.as_str(),
                title,
                &body,
            );
        }
        delivered
    }
}

impl DefaultTargetNotifier {
    /// 配信して、成功したかと、端末だけに出すならその端末（端末トークン ID）を返す。
    async fn deliver(&self, mut notification: Notification) -> (bool, Option<i64>) {
        let setting = user_notify_target(&self.db, notification.user_id.as_str()).await;
        // 通知先を端末にしている利用者には、Web の受信箱に残してその端末へ出す（Discord へは送らない）。
        let device = match (&notification.target, &setting) {
            (NotifyTarget::Device(id), _) | (_, Ok(UserNotifyTarget::Device(id))) => Some(*id),
            _ => None,
        };
        if device.is_some() {
            return (crate::inbox::store(&self.db, &notification).await, device);
        }
        // 通知先を Web にしている利用者（Discord 未連携の既定）には、送信先の指定にかかわらず受信箱へ届ける。
        // Discord の DM・チャンネルはその利用者の Discord ID が無いと送れないため。
        if notification.target == NotifyTarget::Web || matches!(setting, Ok(UserNotifyTarget::Web))
        {
            return (crate::inbox::store(&self.db, &notification).await, None);
        }
        if notification.target == NotifyTarget::Default {
            notification.target = match setting {
                Ok(UserNotifyTarget::Channel(id)) => NotifyTarget::Channel(id),
                Ok(UserNotifyTarget::Dm | UserNotifyTarget::Web | UserNotifyTarget::Device(_)) => {
                    NotifyTarget::Dm
                }
                Err(e) => {
                    tracing::warn!(
                        user_id = %notification.user_id,
                        error = %e,
                        "既定送信先を取得できないため DM へフォールバック"
                    );
                    NotifyTarget::Dm
                }
            };
        }
        (self.inner.send(notification).await, None)
    }
}

/// 利用者の通知先設定（`users.notify_target_*`・Web の受信箱を含む）に従って配信する notifier を作る。
///
/// [`crate::context::ServiceContext`] を通らない配信（Webhook の通知など）も、これで包めば通知先が Web の
/// 利用者へ受信箱で届く（docs/design/optional_discord.md §6.1）。
#[must_use]
pub fn user_target_notifier(db: Db, inner: Arc<dyn Notifier>) -> Arc<dyn Notifier> {
    Arc::new(DefaultTargetNotifier::new(db, inner))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{seeded_db, RecordingNotifier};
    use yuuka_db::map_sqlite;

    /// `seeded_db` のマイグレーションが作る users 表へ既定送信先を書く。
    async fn insert_user(db: &Db, user: &str, kind: &str, id: Option<&str>) {
        let (user, kind, id) = (user.to_owned(), kind.to_owned(), id.map(str::to_owned));
        db.writer
            .execute(move |conn| {
                conn.execute(
                    "INSERT INTO users \
                       (id, username, salt, notify_target_type, notify_target_id) \
                     VALUES (?1, ?1, '', ?2, ?3)",
                    rusqlite::params![user, kind, id],
                )
                .map_err(map_sqlite)?;
                Ok(())
            })
            .await
            .unwrap();
    }

    async fn resolved_target(db: Db, target: NotifyTarget, user: &str) -> NotifyTarget {
        let rec = Arc::new(RecordingNotifier::new(true));
        let notifier = DefaultTargetNotifier::new(db, rec.clone());
        let ok = notifier
            .send(
                Notification::text(UserId::new(user), BotId::new("system_default"), "x")
                    .with_target(target),
            )
            .await;
        assert!(ok);
        let sent = rec.sent.lock().expect("lock");
        sent[0].target.clone()
    }

    #[tokio::test]
    async fn default_target_follows_user_setting() {
        let (db, _dir) = seeded_db("");
        insert_user(&db, "chan", "channel", Some("c-default")).await;
        insert_user(&db, "dm", "dm", None).await;

        assert_eq!(
            resolved_target(db.clone(), NotifyTarget::Default, "chan").await,
            NotifyTarget::Channel("c-default".to_owned())
        );
        assert_eq!(
            resolved_target(db.clone(), NotifyTarget::Default, "dm").await,
            NotifyTarget::Dm
        );
        // users 行が無いユーザーは DM。
        assert_eq!(
            resolved_target(db, NotifyTarget::Default, "nobody").await,
            NotifyTarget::Dm
        );
    }

    #[tokio::test]
    async fn web_users_get_notifications_in_the_inbox_instead_of_discord() {
        let (db, _dir) = seeded_db("");
        insert_user(&db, "web", "web", None).await;
        let rec = Arc::new(RecordingNotifier::new(true));
        let notifier = DefaultTargetNotifier::new(db.clone(), rec.clone());
        for target in [
            NotifyTarget::Default,
            NotifyTarget::Dm,
            NotifyTarget::Channel("c".to_owned()),
        ] {
            let n = Notification::text(UserId::new("web"), BotId::new("system_default"), "届いた")
                .with_target(target);
            assert!(notifier.send(n).await);
        }
        assert_eq!(rec.count(), 0, "Discord へは送らない");
        let stored: Vec<String> = db
            .read
            .read(|conn| {
                let mut stmt = conn
                    .prepare("SELECT content FROM web_notifications WHERE user_id = 'web'")
                    .map_err(map_sqlite)?;
                let rows = stmt.query_map([], |r| r.get(0)).map_err(map_sqlite)?;
                rows.collect::<Result<Vec<_>, _>>().map_err(map_sqlite)
            })
            .await
            .unwrap();
        assert_eq!(stored, vec!["届いた".to_owned(); 3]);

        // 明示の Web 宛ては、通知先が DM の利用者でも受信箱へ。
        insert_user(&db, "dm", "dm", None).await;
        let n = Notification::text(UserId::new("dm"), BotId::new("system_default"), "web")
            .with_target(NotifyTarget::Web);
        assert!(notifier.send(n).await);
        assert_eq!(rec.count(), 0);
    }

    /// 届いた通知だけを Android アプリ（端末連携のハブ）にも積む。失敗した通知は積まない（再試行で重ねない）。
    #[tokio::test]
    async fn delivered_notifications_are_mirrored_to_the_device_hub() {
        let hub = yuuka_device::DeviceHub::global();
        let (db, _dir) = seeded_db("");
        let user = "device-mirror-user";
        insert_user(&db, user, "dm", None).await;
        let first = hub
            .poll(
                user,
                None,
                None,
                std::time::Duration::ZERO,
                Default::default(),
            )
            .await;

        let failing =
            DefaultTargetNotifier::new(db.clone(), Arc::new(RecordingNotifier::new(false)));
        let n = Notification::text(UserId::new(user), BotId::new("b"), "失敗");
        assert!(!failing.send(n).await);

        let ok = DefaultTargetNotifier::new(db, Arc::new(RecordingNotifier::new(true)));
        let n = Notification::text(UserId::new(user), BotId::new("b"), "届いた");
        assert!(ok.send(n).await);

        let polled = hub
            .poll(
                user,
                Some(&first.boot_id),
                Some(first.cursor),
                std::time::Duration::ZERO,
                Default::default(),
            )
            .await;
        let events: Vec<_> = polled.events.into_iter().map(|e| e.event).collect();
        assert_eq!(
            events,
            vec![yuuka_device::DeviceEvent::Notification {
                title: "お知らせ".to_owned(),
                body: "届いた".to_owned(),
                bot_id: "b".to_owned(),
            }]
        );
    }

    /// 届いた通知はその Bot のチャット履歴にも残る（お知らせの印付き・LLM コンテキスト外）。失敗した通知は残さない。
    #[tokio::test]
    async fn delivered_notifications_are_kept_in_the_chat() {
        let (db, _dir) = seeded_db("");
        let user = "chat-notice-user";
        insert_user(&db, user, "dm", None).await;

        let failing =
            DefaultTargetNotifier::new(db.clone(), Arc::new(RecordingNotifier::new(false)));
        let n = Notification::text(UserId::new(user), BotId::new("b"), "失敗");
        assert!(!failing.send(n).await);

        let ok = DefaultTargetNotifier::new(db.clone(), Arc::new(RecordingNotifier::new(true)));
        let n = Notification::text(UserId::new(user), BotId::new("b"), "  会議の 10 分前です  ");
        assert!(ok.send(n).await);

        let rows: Vec<(String, String, String, i64, i64)> = db
            .read
            .read(move |conn| {
                let mut stmt = conn
                    .prepare(
                        "SELECT bot_id, role, content, is_notice, is_notification \
                         FROM message_logs WHERE user_id = ?1 AND source = 'pwa'",
                    )
                    .map_err(map_sqlite)?;
                let rows = stmt
                    .query_map([user], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                    })
                    .map_err(map_sqlite)?;
                rows.collect::<Result<Vec<_>, _>>().map_err(map_sqlite)
            })
            .await
            .unwrap();
        assert_eq!(
            rows,
            vec![(
                "b".to_owned(),
                "assistant".to_owned(),
                "会議の 10 分前です".to_owned(),
                1,
                1
            )]
        );
    }

    #[tokio::test]
    async fn explicit_targets_ignore_user_setting() {
        let (db, _dir) = seeded_db("");
        insert_user(&db, "chan", "channel", Some("c-default")).await;

        assert_eq!(
            resolved_target(db.clone(), NotifyTarget::Dm, "chan").await,
            NotifyTarget::Dm
        );
        assert_eq!(
            resolved_target(db, NotifyTarget::Channel("c1".to_owned()), "chan").await,
            NotifyTarget::Channel("c1".to_owned())
        );
    }

    #[tokio::test]
    async fn null_notifier_reports_undelivered() {
        let n = NullNotifier;
        let ok = n
            .send(Notification::text(
                UserId::new("u"),
                BotId::new("system_default"),
                "hi",
            ))
            .await;
        assert!(!ok);
    }

    #[tokio::test]
    async fn recording_notifier_captures_content_and_target() {
        let rec = RecordingNotifier::new(true);
        let ok = rec
            .send(
                Notification::text(UserId::new("u"), BotId::new("b"), "x")
                    .with_target(NotifyTarget::Channel("c1".to_owned())),
            )
            .await;
        assert!(ok);
        let sent = rec.sent.lock().expect("lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].content, "x");
        assert!(sent[0].embeds.is_empty());
        assert_eq!(sent[0].target, NotifyTarget::Channel("c1".to_owned()));
    }

    #[tokio::test]
    async fn recording_notifier_captures_embed_without_text() {
        let rec = RecordingNotifier::new(true);
        let ok = rec
            .send(Notification::embed(
                UserId::new("u"),
                BotId::new("b"),
                EmbedPart {
                    title: Some("通知".to_owned()),
                    description: None,
                    color: 0x58_65_F2,
                    fields: Vec::new(),
                    footer: None,
                },
            ))
            .await;
        assert!(ok);
        let sent = rec.sent.lock().expect("lock");
        assert!(sent[0].content.is_empty());
        assert_eq!(sent[0].embeds.len(), 1);
        assert_eq!(sent[0].embeds[0].title.as_deref(), Some("通知"));
    }
}
