//! 端末連携を使う端末の特定（端末トークン `desktop_tokens` の行）と、FCM の宛先の保存。
//!
//! 通知先に「デバイス」を選べるよう、端末連携（FCM の登録・イベントの読み出し）をはじめたトークンを Android アプリの
//! 端末として記録し（`client = 'android'`）、その端末宛ての通知を届けるためにトークン ID を返す。

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};
use yuuka_db::map_sqlite;
use yuuka_web::Db;

/// 端末のクライアント種別（`desktop_tokens.client`）。
pub const ANDROID: &str = "android";

fn sha256_hex(token: &str) -> String {
    Sha256::digest(token.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 生トークンから端末トークン ID を引き、まだなら Android の端末として記録する。
/// 見つからない・読み書きに失敗したときは `None`（イベントの読み出し自体は止めない）。
pub async fn android_device_id(db: &Db, user_id: &str, raw_token: &str) -> Option<i64> {
    let (hash, uid) = (sha256_hex(raw_token), user_id.to_owned());
    let row = {
        let (hash, uid) = (hash.clone(), uid.clone());
        db.read
            .read(move |conn| {
                conn.query_row(
                    "SELECT id, client FROM desktop_tokens \
                     WHERE token_hash = ?1 AND user_id = ?2 AND revoked = 0",
                    params![hash, uid],
                    |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?)),
                )
                .optional()
                .map_err(map_sqlite)
            })
            .await
    };
    let (id, client) = match row {
        Ok(Some(r)) => r,
        Ok(None) => return None,
        Err(e) => {
            tracing::warn!(error = %e, "端末トークンを読めませんでした");
            return None;
        }
    };
    if client.as_deref() != Some(ANDROID) {
        let res = db
            .writer
            .execute(move |conn| {
                conn.execute(
                    "UPDATE desktop_tokens SET client = ?1 WHERE id = ?2",
                    params![ANDROID, id],
                )
                .map_err(map_sqlite)?;
                Ok(())
            })
            .await;
        if let Err(e) = res {
            tracing::warn!(error = %e, "端末トークンの種別を記録できませんでした");
        }
    }
    Some(id)
}

/// 端末が許可している機能（`location,alarm` のカンマ区切り）を読む。
#[must_use]
pub fn parse_caps(raw: Option<&str>) -> HashSet<String> {
    raw.unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 32)
        .take(16)
        .map(str::to_owned)
        .collect()
}

/// 端末の FCM トークンと許可している機能を保存する（`token` が `None` なら FCM で起こさない）。
///
/// # Errors
/// 書き込みに失敗したとき。
pub async fn set_push(
    db: &Db,
    device: i64,
    token: Option<&str>,
    capabilities: &HashSet<String>,
) -> Result<(), yuuka_core::DbError> {
    let token = token.map(str::to_owned);
    let mut caps: Vec<&str> = capabilities.iter().map(String::as_str).collect();
    caps.sort_unstable();
    let caps = caps.join(",");
    db.writer
        .execute(move |conn| {
            conn.execute(
                "UPDATE desktop_tokens SET push_token = ?1, capabilities = ?2 WHERE id = ?3",
                params![token, caps, device],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}
