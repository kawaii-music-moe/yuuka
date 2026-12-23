//! メール機能の共通の型。

use serde::{Deserialize, Serialize};
use yuuka_core::{BotId, UserId, UserScope};

/// 既定のまとめの時刻（毎日 8 時と 18 時）。
pub const DEFAULT_DIGEST_CRON: &str = "0 8,18 * * *";
/// 保存日数の既定と範囲。下限は、同期が切れたときに取り直す範囲（7 日）と同じ。
pub const DEFAULT_RETENTION_DAYS: i64 = 30;
pub const MIN_RETENTION_DAYS: i64 = 7;
pub const MAX_RETENTION_DAYS: i64 = 365;

/// 利用者 × Bot の設定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailSettings {
    pub enabled: bool,
    /// メール本文を Gemini API へ送ることなどの説明に同意した日時。
    pub consented_at: Option<String>,
    pub digest_cron: String,
    pub urgent_enabled: bool,
    pub retention_days: i64,
    /// まとめの予定時刻を数える起点。
    pub digest_from: String,
}

/// 定期処理の対象（有効にしている利用者 × Bot）。
#[derive(Debug, Clone)]
pub struct MailTarget {
    pub user_id: String,
    pub bot_id: String,
    pub settings: MailSettings,
}

impl MailTarget {
    /// この対象のデータだけを読み書きするスコープ。
    #[must_use]
    pub fn scope(&self) -> UserScope {
        UserScope::new(
            UserId::new(self.user_id.as_str()),
            BotId::new(self.bot_id.as_str()),
        )
    }
}

/// 同期の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncStatus {
    Active,
    /// 続けて失敗している（間隔を空けて再試行中）。
    Error,
    /// 更新トークンが失効した。連携し直すまで直らない。
    NeedsReauth,
    /// Gmail の読み取りが許可されていない。
    NotGranted,
}

impl SyncStatus {
    /// DB・API での表記。
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Error => "error",
            Self::NeedsReauth => "needs_reauth",
            Self::NotGranted => "not_granted",
        }
    }

    /// DB の値から（未知の値は失敗扱い）。
    #[must_use]
    pub fn from_key(key: &str) -> Self {
        match key {
            "active" => Self::Active,
            "needs_reauth" => Self::NeedsReauth,
            "not_granted" => Self::NotGranted,
            _ => Self::Error,
        }
    }

    /// 本人が Google を連携し直さないと直らないか。
    #[must_use]
    pub fn needs_user(self) -> bool {
        matches!(self, Self::NeedsReauth | Self::NotGranted)
    }
}

/// 同期の位置と結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncState {
    pub account_id: i64,
    pub history_id: Option<String>,
    pub status: SyncStatus,
    pub failures: i64,
    pub last_error: Option<String>,
    pub last_synced_at: Option<String>,
    pub next_sync_at: Option<String>,
}

/// 添付の情報（中身は取らない）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentInfo {
    pub name: String,
    pub mime: String,
    pub size: i64,
}

/// 保存したメール 1 通。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMail {
    pub id: i64,
    pub account_id: i64,
    /// 受信した Google アカウントのメールアドレス（原文へのリンクに使う）。
    pub account_email: Option<String>,
    pub provider_message_id: String,
    pub status: String,
    pub rfc_message_id: Option<String>,
    pub sender_name: Option<String>,
    pub sender_address: Option<String>,
    pub recipients: Vec<String>,
    pub list_id: Option<String>,
    pub subject: Option<String>,
    pub received_at: Option<String>,
    pub attachments: Vec<AttachmentInfo>,
    pub body_text: Option<String>,
    pub body_truncated: bool,
    pub rule_id: Option<i64>,
    pub skip_reason: Option<String>,
    /// 本人が除外を解除した（ルールを当てない）。
    pub rule_bypass: bool,
    pub category: Option<String>,
    pub urgent: bool,
    pub summary: Option<String>,
    /// 検証済みの分類・要約（[`crate::analysis::Analysis`] の JSON）。
    pub analysis: Option<String>,
    pub attempts: i64,
    pub last_error: Option<String>,
    /// 報告（まとめか急ぎ）を送り終えたか。
    pub reported: bool,
}
