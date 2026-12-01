//! デスクトップクライアント配布 Web-API（Node `desktopClientRoutes`・auth:user）。
//!
//! `GET /api/desktop/info`（配布バイナリのメタ情報）と `GET /api/desktop/download`
//! （Windows 版 `yuuka-desktop.exe` の添付配信）。バイナリは別途ビルドして
//! 配布ディレクトリ（既定 `dist/downloads`・env `DESKTOP_DOWNLOAD_DIR` で上書き）へ置かれる。
//! ファイルが無い環境（ローカル/本 Rust ランタイム＝exe 非同梱）では info が `available:false` を返し、
//! ダッシュボードがその旨を表示する（Node と同挙動）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Extension, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use yuuka_web::{AppState, AuthenticatedUser};

const EXE_NAME: &str = "yuuka-desktop.exe";

/// 配布バイナリのメタ情報（Node `readDesktopMeta`）。
struct DesktopMeta {
    available: bool,
    size: u64,
    version: String,
    built_at: Option<String>,
}

/// 配布ディレクトリを解決する（env `DESKTOP_DOWNLOAD_DIR` → 既定 `cwd/dist/downloads`）。
fn resolve_download_dir() -> PathBuf {
    std::env::var_os("DESKTOP_DOWNLOAD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("dist")
                .join("downloads")
        })
}

/// デスクトップ配布ルータ（配布ディレクトリを env/cwd から解決して Extension に載せる）。
pub fn routes() -> Router<AppState> {
    routes_in(resolve_download_dir())
}

/// 配布ディレクトリを与えてルータを組む（テスト用に dir 注入可能）。
pub fn routes_in(dir: PathBuf) -> Router<AppState> {
    Router::new()
        .route("/api/desktop/info", get(info))
        .route("/api/desktop/download", get(download))
        .layer(Extension(Arc::new(dir)))
}

/// バイナリのメタ情報を読む（存在しなければ `available:false`・Node `readDesktopMeta`）。
async fn read_meta(dir: &Path) -> DesktopMeta {
    let exe = dir.join(EXE_NAME);
    match tokio::fs::metadata(&exe).await {
        Ok(stat) if stat.is_file() => {
            // version.txt が無くてもバイナリ配布は可能（version 不明扱い）。
            let version = tokio::fs::read_to_string(dir.join("version.txt"))
                .await
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "unknown".to_owned());
            let built_at = stat
                .modified()
                .ok()
                .and_then(|t| jiff::Timestamp::try_from(t).ok())
                .map(yuuka_core::time::iso_millis);
            DesktopMeta {
                available: true,
                size: stat.len(),
                version,
                built_at,
            }
        }
        _ => DesktopMeta {
            available: false,
            size: 0,
            version: "unknown".to_owned(),
            built_at: None,
        },
    }
}

async fn info(
    _user: AuthenticatedUser,
    _state: State<AppState>,
    Extension(dir): Extension<Arc<PathBuf>>,
) -> Response {
    let meta = read_meta(&dir).await;
    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "available": meta.available,
            "filename": EXE_NAME,
            "size": meta.size,
            "version": meta.version,
            "built_at": meta.built_at,
        })),
    )
        .into_response()
}

async fn download(
    _user: AuthenticatedUser,
    _state: State<AppState>,
    Extension(dir): Extension<Arc<PathBuf>>,
) -> Response {
    let meta = read_meta(&dir).await;
    if !meta.available {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({
                "success": false,
                "message": "デスクトップ版のバイナリがまだ配置されていません。デプロイ後にお試しください。",
            })),
        )
            .into_response();
    }
    // exe は非同梱環境が通常のため、存在時のみ読み出す（メモリ読み込み・添付配信）。
    match tokio::fs::read(dir.join(EXE_NAME)).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(
                header::CONTENT_TYPE,
                "application/vnd.microsoft.portable-executable",
            )
            .header(header::CONTENT_LENGTH, bytes.len())
            .header(
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{EXE_NAME}\""),
            )
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, "no-cache")
            .body(axum::body::Body::from(bytes))
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response()),
        // 読み出し失敗（配信途中の消失等）は 404 相当へ縮退。
        Err(_) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "success": false, "message": "配信に失敗しました。" })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {

    use yuuka_test_support::{TestApp, TestDb};

    use axum::http::StatusCode;
    use serde_json::Value;

    fn test_db() -> TestDb {
        TestDb::migrated()
    }

    fn app(dir: std::path::PathBuf) -> TestApp {
        TestApp::new(super::routes_in(dir), test_db())
    }

    async fn get(app: &TestApp, uri: &str) -> (StatusCode, Vec<u8>) {
        let res = app.get(uri).await;
        (res.status, res.body.to_vec())
    }

    #[tokio::test]
    async fn info_reports_unavailable_when_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let app = app(tmp.path().join("missing"));
        let (st, body) = get(&app, "/api/desktop/info").await;
        assert_eq!(st, StatusCode::OK);
        let j: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(j["available"], false);
        assert_eq!(j["filename"], "yuuka-desktop.exe");
        assert_eq!(j["version"], "unknown");
        assert!(j["built_at"].is_null());

        let (st, _) = get(&app, "/api/desktop/download").await;
        assert_eq!(st, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn info_and_download_when_present() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().to_path_buf();
        std::fs::write(dir.join("yuuka-desktop.exe"), b"MZ\x00\x01binary").unwrap();
        std::fs::write(dir.join("version.txt"), "1.2.3\n").unwrap();

        let app = app(dir.clone());
        let (st, body) = get(&app, "/api/desktop/info").await;
        assert_eq!(st, StatusCode::OK);
        let j: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(j["available"], true);
        assert_eq!(j["version"], "1.2.3");
        assert_eq!(j["size"], 10);
        assert!(j["built_at"].as_str().unwrap().ends_with('Z'));

        let (st, bytes) = get(&app, "/api/desktop/download").await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(bytes, b"MZ\x00\x01binary");
    }
}
