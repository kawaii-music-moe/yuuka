//! Google 外部サブシステムのシーム（OAuth / Calendar / Drive バックアップ）と OAuth state ストア。
//!
//! Node は `googleapis` / `googleCalendarService` / `backupService` を直接呼ぶが、本移植ではこれらの
//! HTTP サブシステムを**ポート（trait）越し**にし、gateway 未配線時は [`NullGoogleOAuth`] /
//! [`NullCalendar`] / [`NullBackup`] へ縮退する（admin の `BotRuntime` シームと同方針）。**DB 効果
//! （アカウント行の作成/削除・primary 付替え・カレンダー列更新）は常に完全に働く**。実 HTTP 実装を
//! 注入すれば live 化する。

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Serialize;

/// カレンダーの最小サマリ（`/api/status` と integrated のカレンダー一覧で返す形）。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CalendarSummary {
    pub id: String,
    pub summary: String,
}

/// OAuth トークン交換の結果（refresh_token は再同意が無いと来ないため `Option`）。
#[derive(Debug, Clone, Default)]
pub struct GoogleTokens {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    /// 利用者が実際に許可したスコープ（応答の `scope`）。同意画面で一部だけ外されることがある。
    pub scopes: Vec<String>,
}

impl GoogleTokens {
    /// Gmail の読み取りが許可されたか。
    #[must_use]
    pub fn gmail_granted(&self) -> bool {
        self.scopes.iter().any(|s| s == crate::gmail::GMAIL_SCOPE)
    }
}

/// userinfo から取れる利用者のプロフィール（取れなかった項目は `None`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoogleProfile {
    pub email: Option<String>,
    pub name: Option<String>,
    pub picture: Option<String>,
}

/// Google サブシステム呼び出しの失敗（内部詳細は握り潰し、ルートは固定メッセージへ写像）。
#[derive(Debug, Clone)]
pub enum GoogleError {
    /// システムに Google OAuth2 クライアント設定が無い（`isGoogleOAuthConfigured=false`）。
    NotConfigured,
    /// リフレッシュトークンが使えない（失効・取り消し。`invalid_grant`）。連携し直すまで直らない。
    InvalidGrant,
    /// 上流 HTTP / トークン交換 / ファイル I/O の失敗。
    Upstream(String),
}

/// Google OAuth2 認可コードフローのポート（認可 URL 生成・トークン交換・email 取得）。
#[async_trait]
pub trait GoogleOAuthPort: Send + Sync {
    /// システムに OAuth2 クライアント設定（ID/Secret）が登録されているか。
    fn is_configured(&self) -> bool;
    /// 同意画面の認可 URL を生成する（`access_type=offline` / `prompt=consent` / スコープ + state）。
    /// `gmail` が true のときだけ、通常のスコープに Gmail の読み取りを足す。
    fn auth_url(&self, redirect_uri: &str, state: &str, gmail: bool) -> String;
    /// 認可コードをトークンへ交換する。
    async fn exchange_code(
        &self,
        redirect_uri: &str,
        code: &str,
    ) -> Result<GoogleTokens, GoogleError>;
    /// アクセストークンからユーザーのプロフィール（email・表示名・アイコン）を取得する（失敗は既定値・非致命）。
    async fn fetch_profile(&self, access_token: &str) -> GoogleProfile;
}

/// gateway 未配線時の OAuth 縮退（未設定扱い）。
pub struct NullGoogleOAuth;

#[async_trait]
impl GoogleOAuthPort for NullGoogleOAuth {
    fn is_configured(&self) -> bool {
        false
    }
    fn auth_url(&self, _redirect_uri: &str, _state: &str, _gmail: bool) -> String {
        String::new()
    }
    async fn exchange_code(
        &self,
        _redirect_uri: &str,
        _code: &str,
    ) -> Result<GoogleTokens, GoogleError> {
        Err(GoogleError::NotConfigured)
    }
    async fn fetch_profile(&self, _access_token: &str) -> GoogleProfile {
        GoogleProfile::default()
    }
}

/// Google Calendar のポート（キャッシュ済み一覧の取得 + アカウント別一覧 + キャッシュ無効化）。
#[async_trait]
pub trait CalendarPort: Send + Sync {
    /// ユーザーの primary アカウントのカレンダー一覧（`/api/status`）。Google の応答を待たない
    /// （[`CalendarEventsPort::known_calendars`] と同じ取り方）。
    async fn cached_calendars(&self, user_id: &str) -> Vec<CalendarSummary>;
    /// 特定アカウントのカレンダー一覧を取得する（integrated `GET :id/calendars`）。
    async fn list_for_account(
        &self,
        user_id: &str,
        account_id: i64,
    ) -> Result<Vec<CalendarSummary>, GoogleError>;
    /// アカウント単位のキャッシュ（カレンダー一覧・アクセストークン）を無効化する。連携し直した・解除したときに呼ぶ。
    fn invalidate_account(&self, account_id: i64);
}

/// gateway 未配線時の Calendar 縮退（空一覧・キャッシュ無効化は no-op）。
pub struct NullCalendar;

#[async_trait]
impl CalendarPort for NullCalendar {
    async fn cached_calendars(&self, _user_id: &str) -> Vec<CalendarSummary> {
        Vec::new()
    }
    async fn list_for_account(
        &self,
        _user_id: &str,
        _account_id: i64,
    ) -> Result<Vec<CalendarSummary>, GoogleError> {
        Ok(Vec::new())
    }
    fn invalidate_account(&self, _account_id: i64) {}
}

/// 予定の書き込み先として解決した Google アカウント。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedGoogleAccount {
    pub account_id: i64,
    /// 登録先を指定しないときのカレンダー（アカウントの既定・未設定なら `primary`）。
    pub default_calendar_id: String,
}

/// Google カレンダーへ登録する予定。日時はサーバーのローカル暦（`'YYYY-MM-DD HH:MM:SS'`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleEventInput {
    pub title: String,
    pub description: Option<String>,
    pub start_local: String,
    /// 省略時は開始の 1 時間後。
    pub end_local: Option<String>,
}

/// Google カレンダーから読んだ予定。日時はサーバーのローカル暦（`'YYYY-MM-DD HH:MM:SS'`）へ換算済み。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleEvent {
    pub id: String,
    pub title: String,
    pub description: String,
    pub start_local: String,
    pub end_local: Option<String>,
}

/// Google カレンダーの予定の読み書き（Yuuka の予定との同期）。
#[async_trait]
pub trait CalendarEventsPort: Send + Sync {
    /// エージェントが予定の書き込みに使うアカウント（連携していなければ `None`）。
    async fn account_for(&self, user_id: &str, bot_id: &str) -> Option<LinkedGoogleAccount>;
    /// Google → Yuuka の取り込み対象か。アカウントを明示的に割り当てたエージェントだけが対象。
    async fn import_account_for(&self, user_id: &str, bot_id: &str) -> Option<i64>;
    /// アカウントで書き込めるカレンダー一覧。覚えている一覧の期限が切れていれば、取り直すのを待つ（予定の取り込み用）。
    async fn calendars(&self, account_id: i64) -> Result<Vec<CalendarSummary>, GoogleError>;
    /// アカウントで書き込めるカレンダー一覧を、Google の応答を待たずに返す（返答の前に使う）。期限が切れていても前の
    /// 一覧を返して裏で取り直す。取れていなければ空。既定は、覚えておく仕組みの無い実装のため [`Self::calendars`]。
    async fn known_calendars(&self, account_id: i64) -> Vec<CalendarSummary> {
        self.calendars(account_id).await.unwrap_or_default()
    }
    /// 予定を登録し、Google のイベント ID を返す。
    async fn insert_event(
        &self,
        account_id: i64,
        calendar_id: &str,
        event: &GoogleEventInput,
    ) -> Result<String, GoogleError>;
    /// 予定を削除する（既に無ければ成功扱い）。
    async fn delete_event(
        &self,
        account_id: i64,
        calendar_id: &str,
        event_id: &str,
    ) -> Result<(), GoogleError>;
    /// `[from_local, to_local)` に始まる予定を返す（キャンセル済みは除く）。
    async fn list_events(
        &self,
        account_id: i64,
        calendar_id: &str,
        from_local: &str,
        to_local: &str,
    ) -> Result<Vec<GoogleEvent>, GoogleError>;
}

/// 未配線時の縮退（どのエージェントも連携していない扱い）。
pub struct NullCalendarEvents;

#[async_trait]
impl CalendarEventsPort for NullCalendarEvents {
    async fn account_for(&self, _user_id: &str, _bot_id: &str) -> Option<LinkedGoogleAccount> {
        None
    }
    async fn import_account_for(&self, _user_id: &str, _bot_id: &str) -> Option<i64> {
        None
    }
    async fn calendars(&self, _account_id: i64) -> Result<Vec<CalendarSummary>, GoogleError> {
        Err(GoogleError::NotConfigured)
    }
    async fn insert_event(
        &self,
        _account_id: i64,
        _calendar_id: &str,
        _event: &GoogleEventInput,
    ) -> Result<String, GoogleError> {
        Err(GoogleError::NotConfigured)
    }
    async fn delete_event(
        &self,
        _account_id: i64,
        _calendar_id: &str,
        _event_id: &str,
    ) -> Result<(), GoogleError> {
        Err(GoogleError::NotConfigured)
    }
    async fn list_events(
        &self,
        _account_id: i64,
        _calendar_id: &str,
        _from_local: &str,
        _to_local: &str,
    ) -> Result<Vec<GoogleEvent>, GoogleError> {
        Err(GoogleError::NotConfigured)
    }
}

/// 最後まで動いたバックアップの結果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackupReport {
    /// 最後に置いたファイルの URL（1 つも置かなければ空）。
    pub url: String,
    /// 置けた Bot の数。
    pub uploaded: usize,
    /// 置けなかった Bot の名前。
    pub failed: Vec<String>,
}

/// バックアップを頼んだ結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupOutcome {
    /// 最後まで動いた（置けなかった Bot があることもある）。
    Finished(BackupReport),
    /// 始めたが、まだ続いている。
    Continuing,
    /// 同じ利用者のバックアップがすでに動いているので、始めなかった。
    AlreadyRunning,
}

/// 手動バックアップ（Google Drive アップロード）のポート。
#[async_trait]
pub trait BackupPort: Send + Sync {
    /// 利用者の所有 Bot をすべて Drive へバックアップする（Node `runBackup`）。
    async fn run_backup(&self, user_id: &str) -> Result<BackupOutcome, GoogleError>;
}

/// gateway 未配線時のバックアップ縮退（常に失敗＝Node の Google 未連携時 500 と一致）。
pub struct NullBackup;

#[async_trait]
impl BackupPort for NullBackup {
    async fn run_backup(&self, _user_id: &str) -> Result<BackupOutcome, GoogleError> {
        Err(GoogleError::NotConfigured)
    }
}

/// state nonce に束ねる、認可を始めたときの情報。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OAuthRequest {
    /// 認可を始めたセッションの利用者。
    pub user_id: String,
    /// Gmail の読み取りの許可を求めたか。
    pub gmail: bool,
}

/// OAuth の CSRF 対策 state nonce ストア（Node `oauthStateStore` の in-memory フォールバック相当）。
///
/// 一回限りの nonce をセッションユーザーへ束縛して発行し、コールバックで消費して照合する。TTL 経過で
/// 掃除される。web 再起動を跨ぐよう main で 1 度生成し `Extension` 注入する（`DeviceAuthStore` 同方式）。
pub struct OAuthStateStore {
    state: Mutex<HashMap<String, (OAuthRequest, Instant)>>,
    ttl: Duration,
}

impl Default for OAuthStateStore {
    fn default() -> Self {
        Self::new()
    }
}

impl OAuthStateStore {
    /// 既定 TTL 10 分の空ストアを作る。
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Mutex::new(HashMap::new()),
            ttl: Duration::from_secs(600),
        }
    }

    /// セッションユーザーに束縛した一回限りの state nonce を発行する。
    ///
    /// # Errors
    /// CSPRNG 失敗時 [`getrandom::Error`]。
    pub fn create(&self, user_id: &str, gmail: bool) -> Result<String, getrandom::Error> {
        let mut bytes = [0u8; 32];
        getrandom::getrandom(&mut bytes)?;
        let nonce = hex::encode(bytes);
        let now = Instant::now();
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, (_, exp)| *exp > now);
        let request = OAuthRequest {
            user_id: user_id.to_owned(),
            gmail,
        };
        guard.insert(nonce.clone(), (request, now + self.ttl));
        Ok(nonce)
    }

    /// state を消費して、束縛した利用者と求めた許可を返す（一回限り・不在/期限切れは `None`）。
    #[must_use]
    pub fn consume(&self, nonce: &str) -> Option<OAuthRequest> {
        if nonce.is_empty() {
            return None;
        }
        let now = Instant::now();
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, (_, exp)| *exp > now);
        guard.remove(nonce).map(|(request, _)| request)
    }
}

#[cfg(test)]
mod tests {
    use super::{GoogleTokens, OAuthRequest, OAuthStateStore};

    #[test]
    fn state_is_single_use_and_user_bound() {
        let store = OAuthStateStore::new();
        let nonce = store.create("alice", true).expect("nonce");
        // 消費で束縛した利用者と、求めた許可が返る。
        assert_eq!(
            store.consume(&nonce),
            Some(OAuthRequest {
                user_id: "alice".to_owned(),
                gmail: true,
            })
        );
        // 二度目は不在（一回限り）。
        assert_eq!(store.consume(&nonce), None);
        // 空文字は常に None。
        assert_eq!(store.consume(""), None);
    }

    #[test]
    fn gmail_is_granted_only_when_the_response_scope_says_so() {
        let tokens = |scopes: &[&str]| GoogleTokens {
            scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
            ..GoogleTokens::default()
        };
        assert!(tokens(&["openid", crate::gmail::GMAIL_SCOPE]).gmail_granted());
        assert!(!tokens(&["openid"]).gmail_granted());
        assert!(!tokens(&[]).gmail_granted());
    }
}
