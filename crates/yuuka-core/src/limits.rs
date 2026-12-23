//! 利用者ごとの上限（運営者が設定する・docs/design/self_hosting.md §5・issue #240）。
//!
//! どの値も未設定なら制限しない。件数は「利用者 × 全 Bot の合計」で数え、管理者も対象にする。
//! 数える SQL は `yuuka_db::limits` に置く（ここは DB に触らない）。

use jiff::SignedDuration;

use crate::cron_util;
use crate::error::DbError;

/// 件数を制限できるもの。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitedItem {
    Bot,
    Webhook,
    PlaybookSchedule,
    /// 未送信（`pending`）のリマインド。送信済み・キャンセル済みは数えない。
    Reminder,
    Persona,
}

impl LimitedItem {
    /// すべての種類。
    pub const ALL: [Self; 5] = [
        Self::Bot,
        Self::Webhook,
        Self::PlaybookSchedule,
        Self::Reminder,
        Self::Persona,
    ];

    /// 利用者へ見せる呼び名。
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bot => "Bot",
            Self::Webhook => "Webhook",
            Self::PlaybookSchedule => "マクロの定期実行",
            Self::Reminder => "未送信のリマインド",
            Self::Persona => "ペルソナ",
        }
    }
}

/// 利用者ごとの上限。`None` は制限なし、`Some(0)` は「1 件も作れない」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Limits {
    /// `YUUKA_LIMIT_BOTS`
    pub bots: Option<u32>,
    /// `YUUKA_LIMIT_WEBHOOKS`
    pub webhooks: Option<u32>,
    /// `YUUKA_LIMIT_PLAYBOOK_SCHEDULES`
    pub playbook_schedules: Option<u32>,
    /// `YUUKA_LIMIT_REMINDERS`
    pub reminders: Option<u32>,
    /// `YUUKA_LIMIT_PERSONAS`
    pub personas: Option<u32>,
    /// 利用者が決める定期実行の最短間隔（分・`YUUKA_SCHEDULE_MIN_INTERVAL_MINUTES`）。0 も制限なし。
    pub schedule_min_interval_minutes: u32,
}

impl Limits {
    /// `item` の上限件数（制限なしは `None`）。
    #[must_use]
    pub const fn max(&self, item: LimitedItem) -> Option<u32> {
        match item {
            LimitedItem::Bot => self.bots,
            LimitedItem::Webhook => self.webhooks,
            LimitedItem::PlaybookSchedule => self.playbook_schedules,
            LimitedItem::Reminder => self.reminders,
            LimitedItem::Persona => self.personas,
        }
    }

    /// cron 式の発火間隔が最短間隔以上か確かめる。壊れた式はここでは通す（妥当性は登録側が見る）。
    ///
    /// # Errors
    /// 短すぎるとき [`DbError::LimitReached`]。
    pub fn check_interval(&self, expr: &str) -> Result<(), DbError> {
        let minutes = self.schedule_min_interval_minutes;
        if minutes == 0 {
            return Ok(());
        }
        let min = SignedDuration::from_mins(i64::from(minutes));
        if cron_util::min_interval(expr).is_some_and(|gap| gap < min) {
            return Err(DbError::LimitReached(format!(
                "繰り返しの間隔が短すぎます。{minutes} 分以上あけてください。"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_is_unlimited_by_default() {
        assert!(Limits::default().check_interval("* * * * *").is_ok());
    }

    #[test]
    fn interval_shorter_than_the_minimum_is_refused() {
        let limits = Limits {
            schedule_min_interval_minutes: 15,
            ..Limits::default()
        };
        for ok in ["*/15 * * * *", "0 * * * *", "0 9 * * 1", "bad"] {
            assert!(limits.check_interval(ok).is_ok(), "{ok}");
        }
        for ng in ["* * * * *", "*/14 * * * *", "0,10 9 * * 1"] {
            assert!(
                matches!(
                    limits.check_interval(ng),
                    Err(DbError::LimitReached(message)) if message.contains("15 分")
                ),
                "{ng}"
            );
        }
    }
}
