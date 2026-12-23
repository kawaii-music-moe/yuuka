//! yuuka-mail — メールの受信・要約・報告（issue #263 の最初の版）。
//!
//! 流れは「受信 → 除外ルール → 分類・要約 → 報告」。段階ごとに DB へ保存してから次へ進むので、LLM や
//! 通知先が止まっていても受信は続き、直れば途中から再開する（[`pipeline`]）。
//!
//! # 権限の境界
//! - 自動で行うのは要約と報告まで。予定・家計・ToDo の登録や返信はここから呼べない（依存も持たない）。
//! - Gmail は読むだけ（[`yuuka_google::GmailPort`] に書き込みの操作が無い）。既読・ラベルは変えない。
//! - メールの内容はデータとして扱う。LLM にはツールを渡さず、返せるのは [`analysis`] の決まった形の JSON
//!   だけ。ルール・報告先・設定を変えられるのは、ログインした本人の Web-API（[`routes`]）だけ。
//! - 除外（`skip_ai`）は捨てるのではなく、内容と理由を残して後から処理し直せる。判定できない・解析に
//!   失敗したメールは除外にせず、再試行のあと「要確認」にして報告する。
//!
//! LLM と通知の実体は supervisor がポート（[`MailLlm`]・[`MailNotifier`]）で渡す。
//! DAG: `mail → google, web, db, core`。

pub mod analysis;
pub mod mime;
pub mod model;
pub mod pipeline;
pub mod repo;
pub mod report;
pub mod routes;
pub mod rules;

pub use pipeline::{LlmReply, MailLlm, MailNotifier, MailPipeline};
pub use routes::routes;
