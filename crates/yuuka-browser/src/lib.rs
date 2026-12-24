//! yuuka-browser — browser 系 Gemini ツール（Node `browserModule`/`browserService` パリティ）。
//!
//! 本増分は非対話の 3 本（`searchWeb`/`fetchDynamicPage`/`takePageScreenshot`）。chromium は
//! CLI（`--dump-dom`/`--screenshot`）でのみ起動し、CDP を要する対話セッション 6 本
//! （`browserInteractive*`）と `browserFillCredential`（credential 復号）は後続増分。
//!
//! 依存の向き: supervisor → yuuka-browser → yuuka-core（他ドメイン非依存）。ツール露出は既定
//! （secretary・Node browserModule `cap:"secretary"`）。

mod chromium;
mod interactive;
mod limit;
mod markdown;
mod proxy;
mod search;
mod sessions;
mod site_fill;
mod tools;

/// 対話ブラウザの per-user セッション管理。supervisor が 1 つ生成し、対話 6 ツールと
/// `browserFillCredential`（yuuka-credential）へ同じ Arc を注入する。
pub use interactive::BrowserManager;
/// `browserFillCredential` の照合つき入力（`BrowserManager` が実装・テストでは差し替える）。
pub use site_fill::{
    url_matches_site, CredentialField, FillError, FillField, SiteCredentialFiller,
};
pub use tools::tools;
/// 外向き URL の SSRF 検査。既存利用者向けに共通クレートの API を再公開する。
pub use yuuka_outbound::assert_safe_outbound_url;

/// 現在時刻の UNIX ミリ秒（スクリーンショットの一時ディレクトリ名・保存ファイル名用・取れなければ 0）。
fn unix_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}
