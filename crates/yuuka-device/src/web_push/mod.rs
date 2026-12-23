//! PWA の Web Push（issue #277・docs/design/web_push.md）。
//!
//! PWA を閉じていても通知が届くよう、ブラウザのプッシュサービス（RFC 8030）へ送る。
//!
//! - 通知は [`notify`] に渡す。届ける対象の利用者か・どの端末かはここで決めるので、呼び出し側は気にしない。
//! - 本文は購読ごとの鍵で暗号化する（[`crypto`]・RFC 8291）。プッシュサービスは内容を読めない。
//! - 宛先の URL は利用者のブラウザが渡してくるので、内部のアドレスへは接続しない（yuuka-outbound）。
//! - 購読が失効していたら（404 / 410）登録を消す。
//! - VAPID の鍵は初回起動時に作って DB に保存する（[`store`]）。設定は要らない。

mod crypto;
pub mod routes;
mod store;

use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use backon::{BackoffBuilder, ExponentialBuilder};
use reqwest::header::{AUTHORIZATION, CONTENT_ENCODING, CONTENT_TYPE};
use reqwest::Url;
use serde_json::json;
use yuuka_core::text::truncate_chars;
use yuuka_core::BotId;
use yuuka_crypto::SystemCrypto;
use yuuka_web::Db;

use crate::hub::EVENT_TTL;
use crypto::{ClientKeys, VapidKey};
use store::Target;

/// プッシュサービスの応答を待つ時間。
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// 一時的な失敗のときに送り直す回数と、最初の間隔。
const MAX_RETRIES: usize = 2;
const RETRY_DELAY: Duration = Duration::from_secs(3);
/// 通知に載せる文字数の上限。JSON にしても 1 通の上限（約 4 KB）に収まる長さにする。
const MAX_TITLE_CHARS: usize = 80;
const MAX_BODY_CHARS: usize = 500;
/// 「内容を隠す」ときの文面。
const HIDDEN_TITLE: &str = "Yuuka";
const HIDDEN_BODY: &str = "新しいお知らせがあります。";

/// Web Push の送信者（[`init`] で 1 プロセスに 1 つ）。
struct WebPush {
    db: Db,
    http: reqwest::Client,
    key: VapidKey,
    /// VAPID の `sub`（プッシュサービスの運営者が連絡するときの宛先）。
    subject: String,
}

static WEB_PUSH: OnceLock<Arc<WebPush>> = OnceLock::new();

/// Web Push を使えるようにする（起動時に 1 度）。
///
/// # Errors
/// VAPID の鍵を読み書きできない・HTTP クライアントを作れないとき（呼び出し側は警告して Web Push なしで続ける）。
pub async fn init(db: Db, crypto: &SystemCrypto, base_url: &str) -> Result<(), String> {
    let key = store::load_or_create_vapid(&db, crypto).await?;
    let http = yuuka_outbound::guarded_client(SEND_TIMEOUT).map_err(|e| e.to_string())?;
    let push = WebPush {
        db,
        http,
        key,
        subject: vapid_subject(base_url),
    };
    WEB_PUSH
        .set(Arc::new(push))
        .map_err(|_| "Web Push は初期化済みです".to_owned())
}

/// ブラウザの `applicationServerKey` に渡す公開鍵（Web Push を使えないときは `None`）。
fn public_key() -> Option<&'static str> {
    WEB_PUSH.get().map(|push| push.key.public_key())
}

/// VAPID の `sub`。https の URL か mailto: でなければならない（RFC 8292 §2.1）。
fn vapid_subject(base_url: &str) -> String {
    if base_url.starts_with("https://") {
        base_url.to_owned()
    } else {
        // BASE_URL の無い開発環境。プッシュサービスによっては断られる。
        "https://localhost".to_owned()
    }
}

/// 通知を利用者の端末へ送る（待たずに別タスクで送る）。Web Push を使えない・送らない設定なら何もしない。
pub fn notify(user_id: &str, bot_id: &str, title: &str, body: &str) {
    let Some(push) = WEB_PUSH.get().cloned() else {
        return;
    };
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let message = Message::new(bot_id, title, body);
    let user_id = user_id.to_owned();
    handle.spawn(async move { push.deliver(&user_id, &message).await });
}

/// 1 通の通知。
struct Message {
    /// 開くチャットの Bot（PWA に出ない案内役のときは `None`）。
    agent: Option<String>,
    title: String,
    body: String,
    /// 通知の印。送り直しで同じ通知が 2 つ並ばないようにする。
    tag: String,
}

impl Message {
    fn new(bot_id: &str, title: &str, body: &str) -> Self {
        // 本文が「【題名】」で始まる通知（Embed を文字にしたもの）は、題名を 2 度出さない。
        let body = body
            .strip_prefix(&format!("【{title}】"))
            .map(str::trim_start)
            .filter(|rest| !rest.is_empty())
            .unwrap_or(body);
        let mut tag = [0u8; 8];
        if let Err(e) = getrandom::getrandom(&mut tag) {
            tracing::debug!(error = %e, "Web Push の印を作れません");
        }
        Self {
            agent: (bot_id != BotId::SYSTEM_DEFAULT).then(|| bot_id.to_owned()),
            title: truncate_chars(title, MAX_TITLE_CHARS).to_owned(),
            body: truncate_chars(body, MAX_BODY_CHARS).to_owned(),
            tag: hex::encode(tag),
        }
    }

    /// Service Worker（`clients/pwa/public/sw.js`）が読む JSON。
    fn payload(&self, hide_content: bool) -> Vec<u8> {
        let (title, body) = if hide_content {
            (HIDDEN_TITLE, HIDDEN_BODY)
        } else {
            (self.title.as_str(), self.body.as_str())
        };
        json!({ "title": title, "body": body, "agent": self.agent, "tag": self.tag })
            .to_string()
            .into_bytes()
    }
}

/// 送信の失敗。
#[derive(Debug, PartialEq, Eq)]
enum SendError {
    /// 購読が失効している（登録を消す）。
    Expired,
    /// 一時的な失敗（送り直す）。
    Temporary(String),
    /// 送り直しても変わらない失敗。
    Rejected(String),
}

/// プッシュサービスの応答（RFC 8030 §5・§7.3）。
fn check_status(status: u16) -> Result<(), SendError> {
    match status {
        200..=299 => Ok(()),
        404 | 410 => Err(SendError::Expired),
        408 | 429 | 500..=599 => Err(SendError::Temporary(format!("HTTP {status}"))),
        _ => Err(SendError::Rejected(format!("HTTP {status}"))),
    }
}

/// 宛先として使える URL か（https・内部のアドレスでない・認証情報を含まない）。
fn parse_endpoint(raw: &str) -> Option<Url> {
    yuuka_outbound::assert_safe_outbound_url_without_dns(raw).ok()?;
    Url::parse(raw).ok().filter(|url| url.scheme() == "https")
}

impl WebPush {
    async fn deliver(self: Arc<Self>, user_id: &str, message: &Message) {
        let targets = match store::targets(&self.db, user_id).await {
            Ok(targets) => targets,
            Err(e) => {
                tracing::warn!(error = %e, "Web Push の宛先を読めません");
                return;
            }
        };
        // 応答の遅い端末がほかの端末を待たせないよう、端末ごとに送る。
        for target in targets {
            let push = Arc::clone(&self);
            let payload = message.payload(target.hide_content);
            tokio::spawn(async move { push.send_with_retry(&target, &payload).await });
        }
    }

    /// 失敗はログだけ残す（通知は受信箱とチャットに残っている）。宛先の URL は知っていれば誰でも
    /// 送信を試せる値なので、ログには出さない。
    async fn send_with_retry(&self, target: &Target, payload: &[u8]) {
        let mut delays = ExponentialBuilder::default()
            .with_min_delay(RETRY_DELAY)
            .with_max_times(MAX_RETRIES)
            .build();
        loop {
            match self.send(target, payload).await {
                Ok(()) => return,
                Err(SendError::Expired) => {
                    tracing::info!(
                        subscription = target.id,
                        "Web Push の購読が失効したので登録を消します"
                    );
                    if let Err(e) = store::remove_expired(&self.db, target.id).await {
                        tracing::warn!(error = %e, "Web Push の登録を消せません");
                    }
                    return;
                }
                Err(SendError::Temporary(e)) => {
                    let Some(delay) = delays.next() else {
                        tracing::warn!(subscription = target.id, error = %e, "Web Push を送れません");
                        return;
                    };
                    tokio::time::sleep(delay).await;
                }
                Err(SendError::Rejected(e)) => {
                    tracing::warn!(subscription = target.id, error = %e, "Web Push を断られました");
                    return;
                }
            }
        }
    }

    async fn send(&self, target: &Target, payload: &[u8]) -> Result<(), SendError> {
        let rejected = |e: &str| SendError::Rejected(e.to_owned());
        let url = parse_endpoint(&target.endpoint).ok_or_else(|| rejected("宛先が不正です"))?;
        let keys = ClientKeys::parse(&target.p256dh, &target.auth)
            .ok_or_else(|| rejected("購読の鍵が不正です"))?;
        let body = crypto::encrypt(&keys, payload).map_err(SendError::Rejected)?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| SendError::Rejected(e.to_string()))?
            .as_secs();
        let authorization = self
            .key
            .authorization(&url, &self.subject, now)
            .map_err(SendError::Rejected)?;
        let response = self
            .http
            .post(url)
            .header(AUTHORIZATION, authorization)
            .header(CONTENT_ENCODING, "aes128gcm")
            .header(CONTENT_TYPE, "application/octet-stream")
            // 端末がオフラインなら、この時間だけプッシュサービスに預ける。
            .header("TTL", EVENT_TTL.as_secs().to_string())
            .header("Urgency", "high")
            .body(body)
            .send()
            .await
            .map_err(|e| SendError::Temporary(e.without_url().to_string()))?;
        // 応答の本文は読まない（宛先は利用者が指定できるので、大きさを信用しない）。
        check_status(response.status().as_u16())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn json_of(message: &Message, hide: bool) -> serde_json::Value {
        serde_json::from_slice(&message.payload(hide)).unwrap()
    }

    #[test]
    fn payload_carries_the_notification_or_hides_it() {
        let message = Message::new("bot_1", "予定", "【予定】\n10:00 から会議です");
        let shown = json_of(&message, false);
        assert_eq!(shown["title"], "予定");
        assert_eq!(shown["body"], "10:00 から会議です");
        assert_eq!(shown["agent"], "bot_1");

        let hidden = json_of(&message, true);
        assert_eq!(hidden["title"], HIDDEN_TITLE);
        assert_eq!(hidden["body"], HIDDEN_BODY);
        assert!(!hidden.to_string().contains("会議"));
        assert_eq!(hidden["tag"], shown["tag"]);

        // 題名だけの通知は本文に題名を残す。案内役のチャットは PWA に無い。
        let title_only = Message::new("system_default", "予定", "【予定】");
        assert_eq!(title_only.body, "【予定】");
        assert!(json_of(&title_only, false)["agent"].is_null());
    }

    /// JSON でエスケープされて長くなる文字でも、1 通の上限に収まる。
    #[test]
    fn long_notifications_fit_in_one_message() {
        for c in ["あ", "😀", "\u{1}", "\""] {
            let message = Message::new("bot_1", &c.repeat(1000), &c.repeat(5000));
            assert!(
                message.payload(false).len() <= crypto::MAX_PLAINTEXT_LEN,
                "{c:?}"
            );
        }
    }

    #[test]
    fn statuses_decide_whether_to_retry_or_forget() {
        assert_eq!(check_status(201), Ok(()));
        assert_eq!(check_status(404), Err(SendError::Expired));
        assert_eq!(check_status(410), Err(SendError::Expired));
        for status in [429, 500, 503] {
            assert!(matches!(check_status(status), Err(SendError::Temporary(_))));
        }
        for status in [301, 400, 403, 413] {
            assert!(matches!(check_status(status), Err(SendError::Rejected(_))));
        }
    }

    #[test]
    fn endpoints_must_be_public_https_urls() {
        assert!(parse_endpoint("https://fcm.googleapis.com/fcm/send/abc").is_some());
        for bad in [
            "http://push.example/abc",
            "https://127.0.0.1/abc",
            "https://localhost/abc",
            "https://user:pass@push.example/abc",
            "not a url",
        ] {
            assert!(parse_endpoint(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn subject_is_always_an_https_url() {
        assert_eq!(
            vapid_subject("https://yuuka.example"),
            "https://yuuka.example"
        );
        assert_eq!(vapid_subject("http://127.0.0.1:3000"), "https://localhost");
    }
}
