//! Gmail の読み取り（メールの受信・要約用・issue #263）。
//!
//! 使うのは `gmail.readonly` の読み取り API だけで、既読・ラベル・受信箱・ゴミ箱を変える呼び出しは
//! 持たない。トークンは予定・Drive と同じ [`GoogleHttpClient`] の管理を使う。
//!
//! 差分は `users.history.list`（前回の historyId から）で取り、historyId が古すぎて 404 になったときだけ
//! `users.messages.list` で期間を区切って取り直す。どちらも ID しか返さないので、内容は
//! `users.messages.get` で 1 通ずつ取る。

use async_trait::async_trait;
use serde::Deserialize;
use yuuka_core::text::encode_component;

use crate::http::GoogleHttpClient;
use crate::ports::GoogleError;

/// Gmail の読み取りだけを許すスコープ。
pub const GMAIL_SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";

/// Gmail API の基点。
const GMAIL_ENDPOINT: &str = "https://gmail.googleapis.com/gmail/v1/users/me";
/// 1 回の呼び出しのタイムアウト（本文の大きいメールがあるので、ほかの Google API より長く取る）。
const GMAIL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// 履歴・一覧の 1 ページの件数（API の上限）。
const PAGE_SIZE: &str = "500";
/// 応答 1 件の大きさの上限（バイト）。添付の中身は含まれないので、普通のメールはここまで大きくならない。
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// Gmail の呼び出しの失敗。呼び出し側の対処が変わるものだけを分ける。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GmailError {
    /// 連携アカウントが無い・システムに Google の設定が無い。
    NotLinked,
    /// リフレッシュトークンが失効・取り消し済み。連携し直すまで直らない。
    NeedsReauth,
    /// Gmail の読み取りが許可されていない。
    NotGranted,
    /// 対象が無い（historyId が古すぎる・メールが消えた）。
    NotFound,
    /// 呼び出し回数の上限。時間を空ければ直る。
    RateLimited,
    /// そのほかの失敗（本文は含めない）。
    Upstream(String),
}

impl std::fmt::Display for GmailError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotLinked => f.write_str("Google アカウントが連携されていません"),
            Self::NeedsReauth => f.write_str("Google の連携が切れています"),
            Self::NotGranted => f.write_str("Gmail の読み取りが許可されていません"),
            Self::NotFound => f.write_str("Gmail に対象がありません"),
            Self::RateLimited => f.write_str("Gmail の呼び出し回数の上限に達しました"),
            Self::Upstream(what) => write!(f, "Gmail の呼び出しに失敗しました（{what}）"),
        }
    }
}

impl From<GoogleError> for GmailError {
    fn from(e: GoogleError) -> Self {
        match e {
            GoogleError::NotConfigured => Self::NotLinked,
            GoogleError::InvalidGrant => Self::NeedsReauth,
            GoogleError::Upstream(what) => Self::Upstream(what),
        }
    }
}

/// 履歴・一覧に出てきたメールの ID。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GmailMessageRef {
    pub id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
}

/// 差分・一覧の 1 ページ。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GmailPage {
    pub messages: Vec<GmailMessageRef>,
    pub next_page_token: Option<String>,
    /// 履歴の応答にある、現在のメールボックスの historyId（一覧では `None`）。
    pub history_id: Option<String>,
    /// このページの最後の履歴の ID（途中で打ち切るときに、そこまで進めるため）。
    pub last_record_id: Option<String>,
}

/// メール 1 通（`format=full`）。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GmailMessage {
    pub id: String,
    pub thread_id: Option<String>,
    pub label_ids: Vec<String>,
    /// 受信日時（エポックからのミリ秒の文字列）。
    pub internal_date: Option<String>,
    pub payload: GmailPart,
}

/// MIME の 1 部分（入れ子になる）。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GmailPart {
    pub mime_type: String,
    pub filename: String,
    pub headers: Vec<GmailHeader>,
    pub body: GmailBody,
    pub parts: Vec<GmailPart>,
}

/// ヘッダー 1 行。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct GmailHeader {
    pub name: String,
    pub value: String,
}

/// 部分の中身。添付は `attachment_id` だけで、`data` は来ない。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GmailBody {
    pub attachment_id: Option<String>,
    pub size: i64,
    /// base64url。
    pub data: Option<String>,
}

/// Gmail の読み取り。書き込みの操作は意図して持たない。
#[async_trait]
pub trait GmailPort: Send + Sync {
    /// 現在の historyId（最初の同期・取り直しの起点）。
    async fn current_history_id(&self, account_id: i64) -> Result<String, GmailError>;
    /// `start_history_id` より後に増えたメール。古すぎると [`GmailError::NotFound`]。
    async fn history(
        &self,
        account_id: i64,
        start_history_id: &str,
        page_token: Option<&str>,
    ) -> Result<GmailPage, GmailError>;
    /// `after_epoch_secs`（エポック秒）より後のメールの一覧。
    async fn list_since(
        &self,
        account_id: i64,
        after_epoch_secs: i64,
        page_token: Option<&str>,
    ) -> Result<GmailPage, GmailError>;
    /// メール 1 通の内容。
    async fn message(&self, account_id: i64, message_id: &str) -> Result<GmailMessage, GmailError>;
}

/// 未配線時の縮退（どのアカウントも連携していない扱い）。
pub struct NullGmail;

#[async_trait]
impl GmailPort for NullGmail {
    async fn current_history_id(&self, _account_id: i64) -> Result<String, GmailError> {
        Err(GmailError::NotLinked)
    }
    async fn history(
        &self,
        _account_id: i64,
        _start_history_id: &str,
        _page_token: Option<&str>,
    ) -> Result<GmailPage, GmailError> {
        Err(GmailError::NotLinked)
    }
    async fn list_since(
        &self,
        _account_id: i64,
        _after_epoch_secs: i64,
        _page_token: Option<&str>,
    ) -> Result<GmailPage, GmailError> {
        Err(GmailError::NotLinked)
    }
    async fn message(
        &self,
        _account_id: i64,
        _message_id: &str,
    ) -> Result<GmailMessage, GmailError> {
        Err(GmailError::NotLinked)
    }
}

/// 失敗応答を分類する。本文はメールの内容を含まないが、ログにも残さず理由の判定にだけ使う。
fn classify_failure(status: u16, body: &str) -> GmailError {
    let has = |needle: &str| body.contains(needle);
    match status {
        404 => GmailError::NotFound,
        429 => GmailError::RateLimited,
        403 if has("ACCESS_TOKEN_SCOPE_INSUFFICIENT") || has("insufficientPermissions") => {
            GmailError::NotGranted
        }
        403 if has("rateLimitExceeded")
            || has("userRateLimitExceeded")
            || has("RATE_LIMIT_EXCEEDED")
            || has("rate limit exceeded") =>
        {
            GmailError::RateLimited
        }
        403 if has("accessNotConfigured") || has("SERVICE_DISABLED") => GmailError::Upstream(
            "Google Cloud プロジェクトで Gmail API が有効になっていません".to_owned(),
        ),
        _ => GmailError::Upstream(format!("status {status}")),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ProfileResponse {
    history_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct HistoryResponse {
    history: Vec<HistoryRecord>,
    next_page_token: Option<String>,
    history_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct HistoryRecord {
    id: Option<String>,
    messages_added: Vec<MessageAdded>,
}

#[derive(Debug, Deserialize)]
struct MessageAdded {
    message: GmailMessageRef,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ListResponse {
    messages: Vec<GmailMessageRef>,
    next_page_token: Option<String>,
}

impl From<HistoryResponse> for GmailPage {
    fn from(r: HistoryResponse) -> Self {
        let last_record_id = r.history.iter().rev().find_map(|h| h.id.clone());
        Self {
            messages: r
                .history
                .into_iter()
                .flat_map(|h| h.messages_added)
                .map(|m| m.message)
                .collect(),
            next_page_token: r.next_page_token,
            history_id: r.history_id,
            last_record_id,
        }
    }
}

impl From<ListResponse> for GmailPage {
    fn from(r: ListResponse) -> Self {
        Self {
            messages: r.messages,
            next_page_token: r.next_page_token,
            history_id: None,
            last_record_id: None,
        }
    }
}

impl GoogleHttpClient {
    /// Gmail API を GET で呼び、JSON を読む。
    async fn gmail_get<T: serde::de::DeserializeOwned>(
        &self,
        account_id: i64,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T, GmailError> {
        let access = self.access_token_for_account(account_id).await?;
        let mut resp = self
            .http()
            .get(format!("{GMAIL_ENDPOINT}/{path}"))
            .query(query)
            .bearer_auth(access)
            .timeout(GMAIL_TIMEOUT)
            .send()
            .await
            .map_err(|e| GmailError::Upstream(transport_reason(&e)))?;
        let status = resp.status();
        let mut body: Vec<u8> = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| GmailError::Upstream(transport_reason(&e)))?
        {
            if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(GmailError::Upstream("応答が大きすぎます".to_owned()));
            }
            body.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            let err = classify_failure(status.as_u16(), &String::from_utf8_lossy(&body));
            // 許可の範囲が変わった・取り消された直後は、古いアクセストークンを使い回さない。
            if status.as_u16() == 401 || err == GmailError::NotGranted {
                self.forget_access_token(account_id);
            }
            return Err(err);
        }
        serde_json::from_slice(&body)
            .map_err(|_| GmailError::Upstream("応答を解釈できません".to_owned()))
    }
}

/// 通信の失敗の理由（URL を含めない。検索条件やメールの ID をログ・画面に出さないため）。
fn transport_reason(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "時間切れ".to_owned()
    } else {
        "通信エラー".to_owned()
    }
}

#[async_trait]
impl GmailPort for GoogleHttpClient {
    async fn current_history_id(&self, account_id: i64) -> Result<String, GmailError> {
        let profile: ProfileResponse = self.gmail_get(account_id, "profile", &[]).await?;
        profile
            .history_id
            .ok_or_else(|| GmailError::Upstream("historyId がありません".to_owned()))
    }

    async fn history(
        &self,
        account_id: i64,
        start_history_id: &str,
        page_token: Option<&str>,
    ) -> Result<GmailPage, GmailError> {
        let mut query = vec![
            ("startHistoryId", start_history_id.to_owned()),
            ("historyTypes", "messageAdded".to_owned()),
            ("maxResults", PAGE_SIZE.to_owned()),
        ];
        if let Some(token) = page_token {
            query.push(("pageToken", token.to_owned()));
        }
        let page: HistoryResponse = self.gmail_get(account_id, "history", &query).await?;
        Ok(page.into())
    }

    async fn list_since(
        &self,
        account_id: i64,
        after_epoch_secs: i64,
        page_token: Option<&str>,
    ) -> Result<GmailPage, GmailError> {
        let mut query = vec![
            ("q", format!("after:{after_epoch_secs}")),
            ("maxResults", PAGE_SIZE.to_owned()),
        ];
        if let Some(token) = page_token {
            query.push(("pageToken", token.to_owned()));
        }
        let page: ListResponse = self.gmail_get(account_id, "messages", &query).await?;
        Ok(page.into())
    }

    async fn message(&self, account_id: i64, message_id: &str) -> Result<GmailMessage, GmailError> {
        let path = format!("messages/{}", encode_component(message_id));
        self.gmail_get(account_id, &path, &[("format", "full".to_owned())])
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_classified_by_what_the_caller_must_do() {
        assert_eq!(classify_failure(404, ""), GmailError::NotFound);
        assert_eq!(classify_failure(429, ""), GmailError::RateLimited);
        assert_eq!(
            classify_failure(
                403,
                r#"{"error":{"errors":[{"reason":"rateLimitExceeded"}]}}"#
            ),
            GmailError::RateLimited
        );
        assert_eq!(
            classify_failure(
                403,
                r#"{"error":{"details":[{"reason":"ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}"#
            ),
            GmailError::NotGranted
        );
        assert!(matches!(
            classify_failure(
                403,
                r#"{"error":{"errors":[{"reason":"accessNotConfigured"}]}}"#
            ),
            GmailError::Upstream(what) if what.contains("Gmail API")
        ));
        assert_eq!(
            classify_failure(500, "secret"),
            GmailError::Upstream("status 500".to_owned())
        );
    }

    #[test]
    fn revoked_tokens_ask_for_relinking() {
        assert_eq!(
            GmailError::from(GoogleError::InvalidGrant),
            GmailError::NeedsReauth
        );
        assert_eq!(
            GmailError::from(GoogleError::NotConfigured),
            GmailError::NotLinked
        );
    }

    #[test]
    fn history_page_keeps_added_messages_and_positions() {
        let body = r#"{
            "history": [
                {"id": "101", "messagesAdded": [{"message": {"id": "a", "threadId": "t1"}}]},
                {"id": "105", "messages": [{"id": "x"}]},
                {"id": "107", "messagesAdded": [{"message": {"id": "b"}}, {"message": {"id": "c"}}]}
            ],
            "nextPageToken": "p2",
            "historyId": "200"
        }"#;
        let page: GmailPage = serde_json::from_str::<HistoryResponse>(body)
            .expect("json")
            .into();
        let ids: Vec<&str> = page.messages.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(page.messages[0].thread_id.as_deref(), Some("t1"));
        assert_eq!(page.next_page_token.as_deref(), Some("p2"));
        assert_eq!(page.history_id.as_deref(), Some("200"));
        assert_eq!(page.last_record_id.as_deref(), Some("107"));
        // 変化が無いときは history 自体が来ない。
        let page: GmailPage = serde_json::from_str::<HistoryResponse>(r#"{"historyId":"200"}"#)
            .expect("json")
            .into();
        assert!(page.messages.is_empty());
        assert_eq!(page.last_record_id, None);
    }

    #[test]
    fn message_parses_nested_parts() {
        let body = r#"{
            "id": "m1", "threadId": "t1", "labelIds": ["INBOX", "UNREAD"],
            "internalDate": "1766448000000", "sizeEstimate": 1234,
            "payload": {
                "mimeType": "multipart/mixed",
                "headers": [{"name": "Subject", "value": "件名"}],
                "body": {"size": 0},
                "parts": [
                    {"partId": "0", "mimeType": "text/plain", "body": {"size": 2, "data": "aGk"}},
                    {"partId": "1", "mimeType": "application/pdf", "filename": "a.pdf",
                     "body": {"attachmentId": "att", "size": 10}}
                ]
            }
        }"#;
        let message: GmailMessage = serde_json::from_str(body).expect("json");
        assert_eq!(message.label_ids, ["INBOX", "UNREAD"]);
        assert_eq!(message.payload.headers[0].value, "件名");
        assert_eq!(message.payload.parts[0].body.data.as_deref(), Some("aGk"));
        assert_eq!(message.payload.parts[1].filename, "a.pdf");
        assert_eq!(
            message.payload.parts[1].body.attachment_id.as_deref(),
            Some("att")
        );
    }
}
