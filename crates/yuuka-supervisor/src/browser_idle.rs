//! しばらく使っていない対話ブラウザ（Chromium）を閉じる定期処理。
//!
//! `yuuka-browser` は定期処理の仕組みを知らないので、両者を知る supervisor でサービスにする
//! （[`crate::mail`] と同じ規律）。

use std::sync::Arc;

use async_trait::async_trait;
use yuuka_browser::BrowserManager;
use yuuka_services::{CronService, Schedule, ServiceContext};

/// 確かめる間隔（秒）。新しく開く側は、同時起動数の枠が空くのを 30 秒まで待つ。その間に 1 回は回す。
const INTERVAL_SECS: u64 = 20;

/// 使っていないブラウザを閉じる cron サービス。
pub struct IdleBrowserCloseService(pub Arc<BrowserManager>);

#[async_trait]
impl CronService for IdleBrowserCloseService {
    fn name(&self) -> &'static str {
        "browser_idle"
    }

    fn schedule(&self) -> Schedule {
        Schedule::FixedSecs(INTERVAL_SECS)
    }

    fn run_on_start(&self) -> bool {
        false
    }

    async fn tick(&self, _ctx: &ServiceContext) {
        let closed = self.0.close_idle().await;
        if closed > 0 {
            tracing::info!(closed, "🧹 使っていないブラウザを閉じました");
        }
    }
}
