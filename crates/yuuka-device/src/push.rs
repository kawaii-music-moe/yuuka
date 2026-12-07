//! FCM（Firebase Cloud Messaging・Google Play 開発者サービス）で Android アプリを起こす。
//!
//! アプリは常駐接続をせず、FCM のトークンを `PUT /api/client/device/push` で登録しておく。サーバーは
//! ハブ（[`DeviceHub`]）にイベントを積んだら、その利用者の端末へ中身の無い高優先度のデータメッセージ
//! （`kind=wake`）を送る。起こされたアプリは `GET /api/client/device/events` を待たずに一度だけ読み、
//! 通知・返信・コマンドを処理する。通知の本文や位置情報のコマンドは FCM（Google）を通さない。
//!
//! 送信は FCM HTTP v1 API。認証はサービスアカウント鍵で署名した JWT をアクセストークンに引き換える
//! （OAuth 2.0 の JWT Bearer）。設定（`FCM_*`）が無ければ何もしない（端末へは届かない）。

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine as _;
use ring::rand::SystemRandom;
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Mutex as AsyncMutex;
use yuuka_db::map_sqlite;
use yuuka_web::Db;

use crate::hub::{DeviceHub, EVENT_TTL};

/// FCM の送信に要る OAuth のスコープ。
const SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";
/// サービスアカウント鍵に `token_uri` が無いときの引き換え先。
const DEFAULT_TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
/// アクセストークンの期限の手前で引き換え直す余裕。
const TOKEN_MARGIN: Duration = Duration::from_secs(120);

/// FCM の設定（config.yaml の `FCM_*`）。
#[derive(Debug, Clone)]
pub struct FcmSettings {
    /// サービスアカウント鍵（JSON）のパス。
    pub service_account_file: PathBuf,
    /// Firebase に登録した Android アプリの ID。
    pub android_app_id: String,
    /// Firebase の Web API キー。
    pub api_key: String,
    /// Firebase プロジェクトの番号。
    pub sender_id: String,
}

/// アプリが Firebase を初期化するための値（`GET /api/client/device/push-config`）。どれも秘密ではない。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientConfig {
    pub project_id: String,
    pub application_id: String,
    pub api_key: String,
    pub sender_id: String,
}

#[derive(Deserialize)]
struct ServiceAccount {
    project_id: String,
    client_email: String,
    private_key: String,
    #[serde(default)]
    token_uri: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    #[serde(default)]
    expires_in: Option<u64>,
}

/// FCM の送信者（[`init`] で 1 プロセスに 1 つ）。
pub struct Fcm {
    db: Db,
    http: reqwest::Client,
    client_email: String,
    token_uri: String,
    key: RsaKeyPair,
    client: ClientConfig,
    token: AsyncMutex<Option<(String, Instant)>>,
}

static FCM: OnceLock<Arc<Fcm>> = OnceLock::new();

/// FCM が使えるならアプリに渡す設定。
#[must_use]
pub fn client_config() -> Option<ClientConfig> {
    FCM.get().map(|f| f.client.clone())
}

/// FCM を使えるようにする（起動時に 1 度）。登録済みの端末をハブへ読み込み、ハブがイベントを積んだら
/// 端末を起こすようにする。
///
/// # Errors
/// 鍵ファイルを読めない・形式が違う・端末を読み込めないとき（呼び出し側は警告して FCM なしで続ける）。
pub async fn init(db: Db, http: reqwest::Client, settings: FcmSettings) -> Result<(), String> {
    let raw = std::fs::read_to_string(&settings.service_account_file).map_err(|e| {
        format!(
            "FCM のサービスアカウント鍵を読めません（{}）: {e}",
            settings.service_account_file.display()
        )
    })?;
    let fcm = Arc::new(Fcm::new(db, http, &raw, settings)?);
    for (user_id, device, caps) in fcm.registered_devices().await? {
        DeviceHub::global().register_push_device(&user_id, device, caps);
    }
    if FCM.set(fcm.clone()).is_err() {
        return Err("FCM は初期化済みです".to_owned());
    }
    DeviceHub::global().set_waker(Box::new(move |user_id, device| {
        // ハブは同期の関数から呼ぶので、送信は別タスクで行う（ランタイムの外では送らない）。
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (fcm, user_id) = (fcm.clone(), user_id.to_owned());
        handle.spawn(async move { fcm.wake(&user_id, device).await });
    }));
    Ok(())
}

impl Fcm {
    fn new(
        db: Db,
        http: reqwest::Client,
        raw: &str,
        settings: FcmSettings,
    ) -> Result<Self, String> {
        let account: ServiceAccount = serde_json::from_str(raw)
            .map_err(|e| format!("FCM のサービスアカウント鍵の形式が違います: {e}"))?;
        let key = parse_private_key(&account.private_key)?;
        Ok(Self {
            db,
            http,
            client_email: account.client_email,
            token_uri: account
                .token_uri
                .filter(|u| u.starts_with("https://"))
                .unwrap_or_else(|| DEFAULT_TOKEN_URI.to_owned()),
            key,
            client: ClientConfig {
                project_id: account.project_id,
                application_id: settings.android_app_id,
                api_key: settings.api_key,
                sender_id: settings.sender_id,
            },
            token: AsyncMutex::new(None),
        })
    }

    /// FCM のトークンを登録している端末（利用者 ID・端末トークン ID・許可している機能）。
    async fn registered_devices(&self) -> Result<Vec<(String, i64, HashSet<String>)>, String> {
        self.db
            .read
            .read(|conn| {
                let mut stmt = conn
                    .prepare(
                        "SELECT user_id, id, capabilities FROM desktop_tokens \
                         WHERE revoked = 0 AND push_token IS NOT NULL",
                    )
                    .map_err(map_sqlite)?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, Option<String>>(2)?,
                        ))
                    })
                    .map_err(map_sqlite)?;
                rows.collect::<Result<Vec<_>, _>>().map_err(map_sqlite)
            })
            .await
            .map(|rows| {
                rows.into_iter()
                    .map(|(u, id, caps)| (u, id, crate::token::parse_caps(caps.as_deref())))
                    .collect()
            })
            .map_err(|e| format!("FCM の端末を読み込めません: {e}"))
    }

    /// 利用者の端末（`device` を指定するとその端末だけ）を起こす。失敗はログだけ残す（イベントはハブに
    /// 残るので、次に起こされたときかアプリを開いたときに届く）。
    async fn wake(&self, user_id: &str, device: Option<i64>) {
        let targets = match self.targets(user_id, device).await {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!(error = %e, "FCM の宛先を読めません");
                return;
            }
        };
        if device.is_none() {
            // ログアウト（トークンの失効）した端末はハブからも外す。
            let alive: HashSet<i64> = targets.iter().map(|(id, _)| *id).collect();
            DeviceHub::global().retain_push_devices(user_id, &alive);
        }
        if targets.is_empty() {
            return;
        }
        let access = match self.access_token().await {
            Ok(t) => t,
            Err(e) => {
                tracing::warn!(error = %e, "FCM のアクセストークンを取れません");
                return;
            }
        };
        for (id, token) in targets {
            match self.send(&access, &token).await {
                Ok(()) => {}
                Err(SendError::Unregistered) => {
                    tracing::info!(
                        device = id,
                        "FCM のトークンが無効になったので登録を外します"
                    );
                    if let Err(e) =
                        crate::token::set_push(&self.db, id, None, &HashSet::new()).await
                    {
                        tracing::warn!(error = %e, "FCM のトークンを消せません");
                    }
                    DeviceHub::global().unregister_push_device(user_id, id);
                }
                Err(SendError::Other(e)) => {
                    tracing::warn!(device = id, error = %e, "FCM を送れません")
                }
            }
        }
    }

    async fn targets(
        &self,
        user_id: &str,
        device: Option<i64>,
    ) -> Result<Vec<(i64, String)>, String> {
        let uid = user_id.to_owned();
        self.db
            .read
            .read(move |conn| {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, push_token FROM desktop_tokens \
                         WHERE user_id = ?1 AND revoked = 0 AND push_token IS NOT NULL \
                           AND (?2 IS NULL OR id = ?2)",
                    )
                    .map_err(map_sqlite)?;
                let rows = stmt
                    .query_map(params![uid, device], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
                    })
                    .map_err(map_sqlite)?;
                rows.collect::<Result<Vec<_>, _>>().map_err(map_sqlite)
            })
            .await
            .map_err(|e| e.to_string())
    }

    /// 高優先度のデータメッセージ（中身は `kind=wake` だけ）を 1 通送る。
    async fn send(&self, access: &str, token: &str) -> Result<(), SendError> {
        let url = format!(
            "https://fcm.googleapis.com/v1/projects/{}/messages:send",
            self.client.project_id
        );
        let body = json!({
            "message": {
                "token": token,
                "data": { "kind": "wake" },
                "android": {
                    "priority": "HIGH",
                    // 端末がオフラインでも、ハブがイベントを持っている間は届ける。続けて起こしても 1 通にまとめる。
                    "ttl": format!("{}s", EVENT_TTL.as_secs()),
                    "collapse_key": "wake",
                },
            }
        });
        let res = self
            .http
            .post(url)
            .bearer_auth(access)
            .json(&body)
            .send()
            .await
            .map_err(|e| SendError::Other(e.to_string()))?;
        let status = res.status();
        if status.is_success() {
            return Ok(());
        }
        let text = res.text().await.unwrap_or_default();
        if is_unregistered(status.as_u16(), &text) {
            return Err(SendError::Unregistered);
        }
        Err(SendError::Other(format!(
            "{status}: {}",
            truncate(&text, 300)
        )))
    }

    /// FCM のアクセストークン（期限まで使い回す）。
    async fn access_token(&self) -> Result<String, String> {
        let mut cached = self.token.lock().await;
        if let Some((token, until)) = cached.as_ref() {
            if Instant::now() + TOKEN_MARGIN < *until {
                return Ok(token.clone());
            }
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();
        let assertion = self.sign_jwt(now)?;
        let body = format!(
            "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={assertion}"
        );
        let res = self
            .http
            .post(&self.token_uri)
            .header(
                reqwest::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(body)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = res.status();
        if !status.is_success() {
            let text = res.text().await.unwrap_or_default();
            return Err(format!("{status}: {}", truncate(&text, 300)));
        }
        let token: TokenResponse = res.json().await.map_err(|e| e.to_string())?;
        let until = Instant::now() + Duration::from_secs(token.expires_in.unwrap_or(3600));
        *cached = Some((token.access_token.clone(), until));
        Ok(token.access_token)
    }

    /// サービスアカウントの JWT（RS256・1 時間）。
    fn sign_jwt(&self, now: u64) -> Result<String, String> {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        let claims = json!({
            "iss": self.client_email,
            "scope": SCOPE,
            "aud": self.token_uri,
            "iat": now,
            "exp": now + 3600,
        });
        let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
        let message = format!("{header}.{claims}");
        let mut signature = vec![0u8; self.key.public().modulus_len()];
        self.key
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                message.as_bytes(),
                &mut signature,
            )
            .map_err(|_| "JWT に署名できません".to_owned())?;
        Ok(format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }
}

enum SendError {
    /// トークンが無効（アプリが消された・データが消された）。登録を外す。
    Unregistered,
    Other(String),
}

/// FCM の応答が「このトークンはもう使えない」か。
fn is_unregistered(status: u16, body: &str) -> bool {
    status == 404
        || body.contains("UNREGISTERED")
        || (status == 400 && body.contains("registration token"))
}

/// サービスアカウント鍵の `private_key`（PKCS#8 の PEM）を読む。
fn parse_private_key(pem: &str) -> Result<RsaKeyPair, String> {
    let b64: String = pem
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("-----"))
        .collect();
    let der = STANDARD
        .decode(b64)
        .map_err(|_| "FCM のサービスアカウント鍵の private_key を読めません".to_owned())?;
    RsaKeyPair::from_pkcs8(&der).map_err(|_| {
        "FCM のサービスアカウント鍵の private_key が RSA の PKCS#8 ではありません".to_owned()
    })
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn unregistered_tokens_are_detected() {
        assert!(is_unregistered(404, ""));
        assert!(is_unregistered(
            400,
            r#"{"error":{"details":[{"errorCode":"UNREGISTERED"}]}}"#
        ));
        assert!(is_unregistered(
            400,
            r#"{"error":{"message":"The registration token is not a valid FCM registration token"}}"#
        ));
        assert!(!is_unregistered(500, "internal"));
        assert!(!is_unregistered(401, "UNAUTHENTICATED"));
    }

    #[test]
    fn broken_private_keys_are_rejected() {
        assert!(
            parse_private_key("-----BEGIN PRIVATE KEY-----\n!!!\n-----END PRIVATE KEY-----")
                .is_err()
        );
        assert!(
            parse_private_key("-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----")
                .is_err()
        );
    }
}
