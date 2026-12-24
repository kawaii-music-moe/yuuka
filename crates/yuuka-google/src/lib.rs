//! yuuka-google — Google 連携の共有層（複数アカウント repo + OAuth/Calendar/Drive シーム）。
//!
//! `yuuka-settings`（`/api/status`・`/api/settings/google/*`・`/api/settings/calendars`・
//! `/api/settings/backup/trigger`）と `yuuka-integrated`（`/api/integrated/google/*`・`grants/google`）
//! が共有する。DB 効果は常に完全に働き、外部 HTTP はポート越しに [`NullGoogleOAuth`]/[`NullCalendar`]/
//! [`NullBackup`] へ縮退する。DAG: `google → web, db, core`。

mod account_cache;
pub mod backup;
pub mod bot_package;
mod drive;
pub mod gmail;
pub mod http;
pub mod ports;
pub mod reauth;
pub mod repo;

pub use backup::{
    export_user_database, export_user_database_with_media_dir, exported_timeline_media,
    read_backup_config, BackupConfig, GoogleBackupClient,
};
pub use gmail::{GmailError, GmailPort, NullGmail};
pub use http::GoogleHttpClient;
pub use ports::{
    BackupOutcome, BackupPort, BackupReport, CalendarEventsPort, CalendarPort, CalendarSummary,
    GoogleError, GoogleEvent, GoogleEventInput, GoogleOAuthPort, GoogleProfile, GoogleTokens,
    LinkedGoogleAccount, NullBackup, NullCalendar, NullCalendarEvents, NullGoogleOAuth,
    OAuthRequest, OAuthStateStore,
};
pub use repo::{
    AccountOwner, BotGoogleMode, ExplicitBotAccount, GoogleAccountSafe, PrimaryAccount,
};
