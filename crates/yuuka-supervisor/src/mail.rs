//! メールの要約（[`yuuka_mail::MailPipeline`]）を、定期処理・Gemini・通知へ繋ぐアダプタ。
//!
//! `yuuka-mail` は gemini / services に依存しないため、両者を知る supervisor でサービスを組む
//! （[`crate::memory`] と同じ規律）。
//!
//! Gemini へは会話エンジンを通さず直接頼む。会話用のツールを渡さないので、メール本文に操作の指示が
//! 書かれていても、設定の変更・登録・送信は起こせない。

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use jiff::ZonedDateTime;
use yuuka_core::secrets::wrap_secret;
use yuuka_core::{BotId, EmbedPart, UserId};
use yuuka_crypto::SystemCrypto;
use yuuka_gemini::{Content, GeminiClient, GenerationConfig};
use yuuka_google::GmailPort;
use yuuka_mail::{LlmReply, MailLlm, MailNotifier, MailPipeline};
use yuuka_services::per_user::for_each_user;
use yuuka_services::{CronService, Notification, Notifier, NotifyTarget, Schedule, ServiceContext};
use yuuka_web::Db;

/// 利用者本人の Gemini キーで分類・要約を頼む。
struct GeminiMailLlm {
    db: Db,
    crypto: Option<Arc<SystemCrypto>>,
}

#[async_trait]
impl MailLlm for GeminiMailLlm {
    async fn generate(
        &self,
        user_id: &str,
        system: &str,
        prompt: &str,
        schema: serde_json::Value,
    ) -> LlmReply {
        let cfg = match yuuka_orchestrator::user::user_gemini(&self.db, user_id).await {
            Ok(Some(cfg)) => cfg,
            Ok(None) => return LlmReply::NoKey,
            Err(e) => {
                tracing::warn!(error = %e, "メールの要約: Gemini 設定の読み出しに失敗しました");
                return LlmReply::Failed;
            }
        };
        let Some(crypto) = self.crypto.as_ref() else {
            return LlmReply::NoKey;
        };
        let key = match crypto.decrypt_text(&cfg.encrypted, &cfg.iv, &cfg.tag) {
            Ok(key) => key,
            Err(e) => {
                tracing::warn!(error = %e, "メールの要約: Gemini キーの復号に失敗しました");
                return LlmReply::NoKey;
            }
        };
        let client = match GeminiClient::new(cfg.model, wrap_secret(key)) {
            Ok(client) => client,
            Err(e) => {
                tracing::warn!(error = %e, "メールの要約: Gemini クライアントを構築できません");
                return LlmReply::Failed;
            }
        };
        let config = GenerationConfig {
            temperature: Some(0.0),
            response_mime_type: Some("application/json".to_owned()),
            response_schema: Some(schema),
        };
        match client
            .generate_aux(Some(system), vec![Content::user_text(prompt)], Some(config))
            .await
        {
            Some(resp) => LlmReply::Text(resp.text()),
            None => LlmReply::Failed,
        }
    }
}

/// 報告を利用者の通知先へ届ける。
struct ServiceMailNotifier {
    notifier: Arc<dyn Notifier>,
}

#[async_trait]
impl MailNotifier for ServiceMailNotifier {
    async fn send(&self, user_id: &str, bot_id: &str, embed: EmbedPart) -> bool {
        // メールの内容なので、既定の送信先がサーバーのチャンネルでも、そこへは出さず本人の DM へ送る
        // （通知先が Web・端末の利用者には、この指定にかかわらずそちらへ届く）。
        let notification = Notification::embed(UserId::new(user_id), BotId::new(bot_id), embed)
            .with_target(NotifyTarget::Dm);
        self.notifier.send(notification).await
    }
}

/// 1 人にかける時間の上限（[`MailPipeline::run`]）。遅い人がいても、全員の次の周期を大きく遅らせない。
const TIME_LIMIT: Duration = Duration::from_secs(60);

/// メールの確認・要約・報告を毎分進める cron サービス（Gmail を見る間隔は pipeline が決める）。
pub struct MailDigestService {
    pipeline: Arc<MailPipeline>,
}

impl MailDigestService {
    /// 依存を束ねる。`notifier` は利用者の通知先設定を解決するもの（[`ServiceContext`] の `notifier`）。
    #[must_use]
    pub fn new(
        db: Db,
        crypto: Option<Arc<SystemCrypto>>,
        gmail: Arc<dyn GmailPort>,
        notifier: Arc<dyn Notifier>,
    ) -> Self {
        let llm = Arc::new(GeminiMailLlm {
            db: db.clone(),
            crypto,
        });
        Self {
            pipeline: Arc::new(MailPipeline::new(
                db,
                gmail,
                llm,
                Arc::new(ServiceMailNotifier { notifier }),
            )),
        }
    }
}

#[async_trait]
impl CronService for MailDigestService {
    fn name(&self) -> &'static str {
        "mail_digest"
    }

    fn schedule(&self) -> Schedule {
        Schedule::EveryMinute
    }

    async fn tick(&self, ctx: &ServiceContext) {
        let now = ZonedDateTime::now();
        let targets = self.pipeline.begin(&now, ctx.cross).await;
        let pipeline = self.pipeline.clone();
        for_each_user(
            "メールの要約",
            targets,
            |target| target.user_id.as_str(),
            move |target| {
                let (pipeline, now) = (pipeline.clone(), now.clone());
                async move { pipeline.run(&target, &now, TIME_LIMIT).await }
            },
        )
        .await;
    }
}
