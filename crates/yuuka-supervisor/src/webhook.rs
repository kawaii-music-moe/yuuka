//! Webhook 受信処理（[`yuuka_webhook::RealWebhookProcessor`]）のポートを Discord 配信・補助 LLM へ繋ぐ
//! 合成ルートアダプタ。
//!
//! `yuuka-webhook` は discord/orchestrator/gemini に依存しないため、双方を知る supervisor で橋渡しする
//! （[`crate::MessengerRegistrationDm`] と同じ規律）。

use std::sync::Arc;

use async_trait::async_trait;
use yuuka_core::secrets::wrap_secret;
use yuuka_core::{BotId, EmbedPart, UserId};
use yuuka_crypto::SystemCrypto;
use yuuka_discord::DiscordMessenger;
use yuuka_gemini::{Content, GeminiClient};
use yuuka_services::{Notification, NotifyTarget};
use yuuka_web::Db;
use yuuka_webhook::{AuxTextGenerator, WebhookNotice, WebhookNotifier, WebhookTarget};

/// Webhook 通知を Embed として届ける（Node `sendToUser`）。
///
/// 通知は、生成する ToDo/リマインドと同じユーザー所有 Bot から送る。配信は利用者の通知先設定に従う
/// （[`yuuka_services::user_target_notifier`] で包む。通知先が Web の利用者には受信箱へ届く）。
pub struct MessengerWebhookNotifier {
    notifier: Arc<dyn yuuka_services::Notifier>,
}

impl MessengerWebhookNotifier {
    /// messenger を注入して構築する。
    #[must_use]
    pub fn new(db: Db, messenger: Arc<DiscordMessenger>) -> Self {
        Self {
            notifier: yuuka_services::user_target_notifier(db, messenger),
        }
    }
}

#[async_trait]
impl WebhookNotifier for MessengerWebhookNotifier {
    async fn notify(&self, user_id: &str, bot_id: &str, notice: WebhookNotice) -> bool {
        let target = match notice.target {
            WebhookTarget::Dm => NotifyTarget::Dm,
            WebhookTarget::Channel(id) => NotifyTarget::Channel(id),
        };
        let embed = EmbedPart {
            title: Some(notice.title),
            description: Some(notice.description),
            color: notice.color,
            fields: Vec::new(),
            footer: Some(notice.footer),
        };
        let notification = Notification::embed(UserId::new(user_id), BotId::new(bot_id), embed)
            .with_target(target);
        self.notifier.send(notification).await
    }
}

/// ユーザー本人の Gemini キーで補助生成する（Node `generateAuxText`・ツール無し）。
///
/// キー未設定・暗号鍵未設定・復号失敗・生成失敗はいずれも `None`（受信処理はフォールバック整形へ縮退）。
pub struct GeminiAuxText {
    db: Db,
    crypto: Option<Arc<SystemCrypto>>,
}

impl GeminiAuxText {
    /// DB（キーの読み出し）と crypto（復号）を注入して構築する。
    #[must_use]
    pub fn new(db: Db, crypto: Option<Arc<SystemCrypto>>) -> Self {
        Self { db, crypto }
    }
}

#[async_trait]
impl AuxTextGenerator for GeminiAuxText {
    async fn generate_aux_text(&self, user_id: &str, prompt: &str) -> Option<String> {
        let cfg = match yuuka_orchestrator::user::user_gemini(&self.db, user_id).await {
            Ok(Some(cfg)) => cfg,
            Ok(None) => return None,
            Err(e) => {
                tracing::warn!(error = %e, "補助生成: Gemini 設定の読み出しに失敗しました");
                return None;
            }
        };
        let crypto = self.crypto.as_ref()?;
        let key = match crypto.decrypt_text(&cfg.encrypted, &cfg.iv, &cfg.tag) {
            Ok(key) => key,
            Err(e) => {
                tracing::warn!(error = %e, "補助生成: Gemini キーの復号に失敗しました");
                return None;
            }
        };
        let client = match GeminiClient::new(cfg.model, wrap_secret(key)) {
            Ok(client) => client,
            Err(e) => {
                tracing::warn!(error = %e, "補助生成: Gemini クライアントを構築できません");
                return None;
            }
        };
        let resp = client
            .generate_aux(None, vec![Content::user_text(prompt)], None)
            .await?;
        Some(resp.text())
    }
}

#[async_trait]
impl yuuka_services::auto_tags::TagGenerator for GeminiAuxText {
    async fn generate(&self, user_id: &str, prompt: &str) -> Option<String> {
        AuxTextGenerator::generate_aux_text(self, user_id, prompt).await
    }
}
