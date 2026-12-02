//! Bot 単位のバックアップ（暗号化パッケージ）の Web-API。
//!
//! - `POST /api/settings/backup/pin`：バックアップ用 PIN をあらかじめ設定（置き換え）する。
//! - `POST /api/settings/package/download`：所有 Bot 1 つ分のバックアップをダウンロードする（PIN 入力不要）。
//! - `POST /api/settings/package/import`：ダウンロードしたバックアップと PIN から、新しい Bot を追加する。
//!
//! 作成・復号の本体は [`yuuka_google::bot_package`]（Google Drive の自動バックアップと共用）。

use std::sync::Arc;

use axum::extract::State;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{json, Value};
use yuuka_google::bot_package::{self, BotPackageError};
use yuuka_web::error::bad_request;
use yuuka_web::{ApiError, AppState, AuthenticatedUser};

use crate::SettingsRuntime;

/// 取り込みで受け付けるボディの上限（バックアップは写真等を含み得るため既定の 10MB より大きくする）。
pub(crate) const IMPORT_BODY_LIMIT: usize = 64 * 1024 * 1024;

#[derive(Debug, Deserialize)]
pub(crate) struct PinInput {
    pin: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DownloadInput {
    bot_id: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ImportInput {
    pin: String,
    /// ダウンロードしたファイル（JSON の封筒）をそのまま。
    package: Value,
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(json!({ "success": false, "message": message })),
    )
        .into_response()
}

/// 利用者向けのエラーは 400、DB・暗号の失敗は 500 にする。
fn package_error(e: &BotPackageError) -> Response {
    match e {
        BotPackageError::InvalidPin
        | BotPackageError::PinNotSet
        | BotPackageError::WrongPin
        | BotPackageError::BadPackage(_) => bad_request(&e.to_string()),
        BotPackageError::Crypto | BotPackageError::Db(_) => {
            tracing::warn!(error = %e, "⚠️ [Backup] Bot バックアップの処理に失敗");
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "バックアップの処理に失敗しました。",
            )
        }
    }
}

fn no_crypto() -> Response {
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "サーバーの暗号鍵が設定されていないため、バックアップを扱えません。",
    )
}

// ─── POST /api/settings/backup/pin ───────────────────────────────────────────

pub(crate) async fn set_pin(
    user: AuthenticatedUser,
    State(state): State<AppState>,
    Extension(rt): Extension<Arc<SettingsRuntime>>,
    Json(body): Json<PinInput>,
) -> Response {
    let Some(crypto) = rt.crypto.as_deref() else {
        return no_crypto();
    };
    match bot_package::set_backup_pin(&state.db, crypto, &user.0.user_id, &body.pin).await {
        Ok(()) => {
            yuuka_auth::audit::add_audit_log(
                &state.db,
                &user.0.user_id,
                "backup.pin_set",
                None,
                None,
            )
            .await;
            Json(json!({
                "success": true,
                "message": "バックアップ用のPINコードを設定しました。これ以降に作るバックアップはこのPINコードで開けます。",
            }))
            .into_response()
        }
        Err(e) => package_error(&e),
    }
}

// ─── POST /api/settings/package/download ─────────────────────────────────────

pub(crate) async fn download(
    user: AuthenticatedUser,
    State(state): State<AppState>,
    Extension(rt): Extension<Arc<SettingsRuntime>>,
    Json(body): Json<DownloadInput>,
) -> Response {
    let Some(crypto) = rt.crypto.as_deref() else {
        return no_crypto();
    };
    let uid = &user.0.user_id;
    let key = match bot_package::load_backup_key(&state.db, crypto, uid).await {
        Ok(Some(k)) => k,
        Ok(None) => return package_error(&BotPackageError::PinNotSet),
        Err(e) => return package_error(&e),
    };
    let export = match bot_package::export_bot_database(
        &state.db,
        uid,
        body.bot_id.trim(),
        &state.config.media_dir,
    )
    .await
    {
        Ok(Some(x)) => x,
        Ok(None) => {
            return error_response(
                StatusCode::NOT_FOUND,
                "Botが見つからないか、あなたが作成したBotではありません。",
            )
        }
        Err(e) => return package_error(&BotPackageError::Db(e)),
    };
    let bytes = match bot_package::seal_bot_package(&export, &key) {
        Ok(b) => b,
        Err(e) => return package_error(&e),
    };
    yuuka_auth::audit::add_audit_log(
        &state.db,
        uid,
        "backup.bot_download",
        Some(&export.bot_id),
        None,
    )
    .await;
    let filename = bot_package::package_file_name(&export.bot_name);
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.yuuka.package+json"),
    );
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\"")) {
        headers.insert(CONTENT_DISPOSITION, value);
    }
    (headers, bytes).into_response()
}

// ─── POST /api/settings/package/import ───────────────────────────────────────

pub(crate) async fn import(
    user: AuthenticatedUser,
    State(state): State<AppState>,
    Json(body): Json<ImportInput>,
) -> Result<Response, ApiError> {
    let database = match bot_package::open_bot_package(&body.package, &body.pin) {
        Ok(d) => d,
        Err(e) => return Ok(package_error(&e)),
    };
    let new_id = new_bot_id();
    let bot = match bot_package::import_bot_database(&state.db, &user.0.user_id, database, &new_id)
        .await
    {
        Ok(b) => b,
        Err(e) => return Ok(package_error(&e)),
    };
    yuuka_auth::audit::add_audit_log(
        &state.db,
        &user.0.user_id,
        "backup.bot_import",
        Some(&bot.id),
        None,
    )
    .await;
    Ok(Json(json!({
        "success": true,
        "botId": bot.id,
        "name": bot.name,
        "message": format!(
            "バックアップから「{}」を追加しました。Discord トークンと Bot 専用の API キー、連携の利用許可は引き継がれないため、必要なら設定し直してください。",
            bot.name
        ),
    }))
    .into_response())
}

/// `bot_<uuid v4>`（Bot 作成と同じ形式）。
fn new_bot_id() -> String {
    let mut b = [0u8; 16];
    // CSPRNG 失敗は実質起こらない（起きたら固定バイトで継続＝衝突は主キー制約が拾う）。
    let _ = getrandom::getrandom(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40; // version 4
    b[8] = (b[8] & 0x3f) | 0x80; // variant 10
    let h = hex::encode(b);
    format!(
        "bot_{}-{}-{}-{}-{}",
        h.get(0..8).unwrap_or_default(),
        h.get(8..12).unwrap_or_default(),
        h.get(12..16).unwrap_or_default(),
        h.get(16..20).unwrap_or_default(),
        h.get(20..32).unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::new_bot_id;

    #[test]
    fn bot_id_shape() {
        let id = new_bot_id();
        assert!(id.starts_with("bot_"));
        assert_eq!(id.len(), 4 + 36);
        assert_eq!(id.matches('-').count(), 4);
    }
}
