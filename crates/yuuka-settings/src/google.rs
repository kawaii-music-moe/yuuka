//! Google 連携ルート（Node `settingsRoutes.ts` パリティ）:
//! `GET /api/settings/google/oauth/url`（認可 URL 生成）・`GET .../callback`（トークン交換 + アカウント保存・
//! auth:none + 手動セッション検証 + 302 リダイレクト）・`POST /api/settings/calendars`（同期対象更新）・
//! `POST /api/settings/backup/trigger`（手動バックアップ）。外部 HTTP はシーム越し（未配線時は縮退）。

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::header::LOCATION;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::Deserialize;
use serde_json::{json, Value};
use yuuka_google::{BackupOutcome, GoogleError};
use yuuka_web::error::{bad_request, status_json};
use yuuka_web::{ApiError, AppState, AuthenticatedUser, OptionalUser, ADMIN_PREFIX};

use crate::SettingsRuntime;

/// OAuth コールバック完了後にフロントへ結果を伝える着地先（#34）。
///
/// 旧 Node 版は PWA 分離前提で `/?oauth=...`（ドキュメントルート）へ戻していたが、管理画面 SPA が
/// `ADMIN_PREFIX`（`/manage`）配下に閉じたため、そのままではルートに何も無く連携結果が表示されない
/// （issue #34 症状5）。連携操作の起点である「連携サービス」（`IntegratedOverlay.svelte`）へ戻す。
fn oauth_landing(query: &str) -> String {
    format!("{ADMIN_PREFIX}/integrated/accounts?{query}")
}

/// Google を連携してよいか。1 人 1 アカウントなので、連携が無いか、連携中と同じ email の再認可だけ通す。
fn may_link_google(
    existing: &[yuuka_google::repo::GoogleAccountSafe],
    email: Option<&str>,
) -> bool {
    existing.is_empty() || (email.is_some() && existing.iter().all(|a| a.email.as_deref() == email))
}

/// OAuth の redirect_uri を構築する（Node `buildOAuthRedirectUri`）。base_url があればそれを使い、無ければ
/// localhost/127.0.0.1 のときのみ Host から構築する（攻撃者操作可能な Host での偽装を防ぐ）。不能なら `None`。
fn build_redirect_uri(base_url: Option<&str>, host_header: Option<&str>) -> Option<String> {
    if let Some(b) = base_url.filter(|s| !s.is_empty()) {
        let trimmed = b.trim_end_matches('/');
        return Some(format!("{trimmed}/api/settings/google/oauth/callback"));
    }
    let host = host_header.unwrap_or_default().to_ascii_lowercase();
    let hostname = host.split(':').next().unwrap_or("");
    if hostname == "localhost" || hostname == "127.0.0.1" {
        return Some(format!("http://{host}/api/settings/google/oauth/callback"));
    }
    None
}

fn host_header(headers: &HeaderMap) -> Option<&str> {
    headers.get("host").and_then(|v| v.to_str().ok())
}

// ─── GET /api/settings/google/oauth/url ──────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(crate) struct OAuthUrlQuery {
    /// `gmail=1` なら、通常の許可に Gmail の読み取りを足す（メールの要約を使う人だけ）。
    gmail: Option<String>,
}

/// Gmail の読み取りも求めるか。連携中のアカウントで許可済みなら、通常の再連携でも求める
/// （求めないと、新しいトークンから Gmail の許可だけが落ちてメールの確認が止まる）。
async fn wants_gmail(
    state: &AppState,
    user_id: &str,
    requested: bool,
) -> Result<bool, yuuka_core::DbError> {
    if requested {
        return Ok(true);
    }
    match yuuka_google::repo::get_primary_account(&state.db, user_id).await? {
        Some(account) => yuuka_google::repo::gmail_granted(&state.db, account.id).await,
        None => Ok(false),
    }
}

pub(crate) async fn oauth_url(
    user: AuthenticatedUser,
    Extension(rt): Extension<Arc<SettingsRuntime>>,
    State(state): State<AppState>,
    Query(q): Query<OAuthUrlQuery>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !rt.oauth.is_configured() {
        return Ok(bad_request(
            "システムに Google OAuth2 設定が登録されていません。システム管理者に問い合わせてください。",
        ));
    }
    let Some(redirect_uri) =
        build_redirect_uri(state.config.base_url.as_deref(), host_header(&headers))
    else {
        return Ok((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({
                "success": false,
                "message": "OAuth リダイレクトURIを構築できません。システム管理者に BASE_URL の設定を依頼してください。",
            })),
        )
            .into_response());
    };
    let gmail = wants_gmail(&state, &user.0.user_id, q.gmail.as_deref() == Some("1")).await?;
    // CSRF 対策: セッションユーザーに束縛した一回限りの state nonce を発行する。
    let state_nonce = rt
        .oauth_state
        .create(&user.0.user_id, gmail)
        .map_err(|_| ApiError(yuuka_core::WebError::Internal))?;
    let url = rt.oauth.auth_url(&redirect_uri, &state_nonce, gmail);
    Ok(Json(json!({ "success": true, "url": url })).into_response())
}

// ─── GET /api/settings/google/oauth/callback（auth:none・302 応答） ───────────

#[derive(Debug, Deserialize)]
pub(crate) struct CallbackQuery {
    code: Option<String>,
    state: Option<String>,
}

fn redirect(location: &str) -> Response {
    (StatusCode::FOUND, [(LOCATION, location)]).into_response()
}

pub(crate) async fn oauth_callback(
    maybe_user: OptionalUser,
    Extension(rt): Extension<Arc<SettingsRuntime>>,
    State(state): State<AppState>,
    Query(q): Query<CallbackQuery>,
    headers: HeaderMap,
) -> Response {
    // コールバック時点のセッション確認（auth:none だが手動検証）。
    let Some(session) = maybe_user.0 else {
        return redirect(&oauth_landing("oauth=error&msg=unauthorized"));
    };
    let user_id = session.user_id;

    if !rt.oauth.is_configured() {
        return redirect(&oauth_landing("oauth=error&msg=missing_config"));
    }

    // CSRF 対策: state を消費し、フロー開始時のセッションユーザーと一致するか確認する。
    let state_param = q.state.unwrap_or_default();
    let gmail_requested = match rt.oauth_state.consume(&state_param) {
        Some(request) if request.user_id == user_id => request.gmail,
        _ => return redirect(&oauth_landing("oauth=error&msg=invalid_state")),
    };

    let Some(code) = q.code.filter(|c| !c.is_empty()) else {
        return redirect(&oauth_landing("oauth=error&msg=missing_code"));
    };
    let Some(redirect_uri) =
        build_redirect_uri(state.config.base_url.as_deref(), host_header(&headers))
    else {
        return redirect(&oauth_landing("oauth=error&msg=token_exchange_failed"));
    };

    let tokens = match rt.oauth.exchange_code(&redirect_uri, &code).await {
        Ok(t) => t,
        Err(_) => return redirect(&oauth_landing("oauth=error&msg=token_exchange_failed")),
    };

    // プロフィール取得は非致命（失敗は None・Node は握り潰す）。
    let profile = match tokens.access_token.as_deref() {
        Some(at) => rt.oauth.fetch_profile(at).await,
        None => yuuka_google::GoogleProfile::default(),
    };
    let email = profile.email.clone();

    // Google 連携は 1 人につき 1 アカウント。連携中と同じアカウントの再認可（トークン更新）だけ通す。
    match yuuka_google::repo::list_accounts_safe(&state.db, &user_id).await {
        Ok(existing) => {
            if !may_link_google(&existing, email.as_deref()) {
                return redirect(&oauth_landing("oauth=error&msg=already_linked"));
            }
        }
        Err(_) => return redirect(&oauth_landing("oauth=error&msg=token_exchange_failed")),
    }

    let gmail_granted = tokens.gmail_granted();
    let Some(refresh_token) = tokens.refresh_token else {
        // refresh_token が来ない（再同意なし）→ 明示エラー（URL 生成側で prompt=consent 済み）。
        return redirect(&oauth_landing("oauth=error&msg=no_refresh_token"));
    };

    // リフレッシュトークンをシステム鍵で暗号化して保存する。
    let Some(crypto) = rt.crypto.as_ref() else {
        return redirect(&oauth_landing("oauth=error&msg=token_exchange_failed"));
    };
    let Ok(enc) = crypto.encrypt_text(&refresh_token) else {
        return redirect(&oauth_landing("oauth=error&msg=token_exchange_failed"));
    };
    let account_id = match yuuka_google::repo::add_or_update_account(
        &state.db,
        &user_id,
        email.clone(),
        enc.encrypted,
        enc.iv,
        enc.auth_tag,
        email.clone(),
        profile.name,
        profile.picture,
    )
    .await
    {
        Ok(id) => id,
        Err(_) => return redirect(&oauth_landing("oauth=error&msg=token_exchange_failed")),
    };
    rt.calendar.invalidate_account(account_id);
    // 同意画面で Gmail だけ外されることがあるので、求めたかどうかではなく応答の scope で決める。
    if yuuka_google::repo::set_gmail_granted(&state.db, account_id, gmail_granted)
        .await
        .is_err()
    {
        return redirect(&oauth_landing("oauth=error&msg=token_exchange_failed"));
    }
    yuuka_auth::audit::add_audit_log(
        &state.db,
        &user_id,
        "auth.google_link",
        email.as_deref(),
        None,
    )
    .await;
    redirect(&oauth_landing(match (gmail_requested, gmail_granted) {
        (true, false) => "oauth=error&msg=gmail_not_granted",
        (true, true) => "oauth=success&msg=gmail",
        (false, _) => "oauth=success",
    }))
}

// ─── POST /api/settings/calendars ────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(crate) struct CalendarsInput {
    calendars: Option<Value>,
}

/// JS `String(x)` 相当（カレンダー ID の緩い文字列化・実運用は常に文字列配列）。
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

pub(crate) async fn calendars(
    user: AuthenticatedUser,
    State(state): State<AppState>,
    Json(body): Json<CalendarsInput>,
) -> Result<Response, ApiError> {
    let Some(Value::Array(list)) = body.calendars else {
        return Ok(bad_request(
            "カレンダーリストは配列形式で指定してください。",
        ));
    };
    let calendars: Vec<String> = list.iter().map(js_string).collect();
    yuuka_google::repo::set_user_calendars(&state.db, &user.0.user_id, &calendars).await?;
    Ok(
        Json(json!({ "success": true, "message": "同期対象カレンダーを更新しました。" }))
            .into_response(),
    )
}

// ─── POST /api/settings/backup/trigger ───────────────────────────────────────

pub(crate) async fn backup_trigger(
    user: AuthenticatedUser,
    State(state): State<AppState>,
    Extension(rt): Extension<Arc<SettingsRuntime>>,
) -> Response {
    // Bot ごとのバックアップは PIN 由来の鍵で暗号化する。未設定なら作れないことを先に伝える。
    match yuuka_google::bot_package::has_backup_pin(&state.db, &user.0.user_id).await {
        Ok(true) => {}
        Ok(false) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "success": false,
                    "message": "バックアップ用のPINコードが設定されていません。先にPINコードを設定してください。",
                })),
            )
                .into_response();
        }
        Err(_) => {
            return status_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "通信エラーが発生しました。",
            );
        }
    }
    let outcome = rt.backup.run_backup(&user.0.user_id).await;
    if matches!(
        outcome,
        Ok(BackupOutcome::Finished(_) | BackupOutcome::Continuing)
    ) {
        yuuka_auth::audit::add_audit_log(
            &state.db,
            &user.0.user_id,
            "backup.manual_run",
            None,
            None,
        )
        .await;
    }
    let (status, body) = backup_reply(outcome);
    (status, Json(body)).into_response()
}

/// 手動バックアップの結果を、画面へ返す形にする。
///
/// 画面は `success: true` を「完了しました」と出すので、すべての Bot が終わったときだけ `true` にする。
fn backup_reply(outcome: Result<BackupOutcome, GoogleError>) -> (StatusCode, Value) {
    let (status, message) = match outcome {
        Ok(BackupOutcome::Finished(report)) if report.failed.is_empty() => {
            return (
                StatusCode::OK,
                json!({
                    "success": true,
                    "url": report.url,
                    "message": "手動バックアップが完了しました。",
                }),
            );
        }
        Ok(BackupOutcome::Finished(report)) => {
            let names: String = report.failed.iter().map(|n| format!("「{n}」")).collect();
            let rest = if report.uploaded > 0 {
                "ほかの Bot は完了しています。"
            } else {
                ""
            };
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!(
                    "{names}のバックアップに失敗しました。{rest}Google Drive の空き容量と、\
                     バックアップ先フォルダの設定をご確認ください。"
                ),
            )
        }
        Ok(BackupOutcome::Continuing) => (
            StatusCode::ACCEPTED,
            "データが多いため、まだ続いています。この画面を閉じても止まりません。\
             すべて終わると「最終実行」の時刻が新しくなります。"
                .to_owned(),
        ),
        Ok(BackupOutcome::AlreadyRunning) => (
            StatusCode::CONFLICT,
            "バックアップはすでに実行中です。終わるまでお待ちください。".to_owned(),
        ),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "手動バックアップに失敗しました。Google連携とバックアップ先フォルダの設定をご確認ください。"
                .to_owned(),
        ),
    };
    (status, json!({ "success": false, "message": message }))
}

#[cfg(test)]
mod tests {
    use super::{backup_reply, build_redirect_uri, may_link_google, oauth_landing};
    use axum::http::StatusCode;
    use yuuka_google::repo::GoogleAccountSafe;
    use yuuka_google::{BackupOutcome, BackupReport};

    #[test]
    fn backup_reply_names_the_bots_that_failed() {
        let report = |uploaded, failed: &[&str]| {
            BackupOutcome::Finished(BackupReport {
                url: "https://drive/x".to_owned(),
                uploaded,
                failed: failed.iter().map(|n| (*n).to_owned()).collect(),
            })
        };
        let (status, body) = backup_reply(Ok(report(2, &[])));
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["success"], true);
        assert_eq!(body["url"], "https://drive/x");

        let (_, body) = backup_reply(Ok(report(1, &["秘書", "執事"])));
        assert_eq!(body["success"], false);
        let message = body["message"].as_str().unwrap();
        assert!(message.starts_with("「秘書」「執事」のバックアップに失敗しました。"));
        assert!(message.contains("ほかの Bot は完了しています。"));

        let (_, body) = backup_reply(Ok(report(0, &["秘書"])));
        assert!(!body["message"].as_str().unwrap().contains("ほかの Bot"));

        // 終わっていないものを、完了として見せない。
        for outcome in [BackupOutcome::Continuing, BackupOutcome::AlreadyRunning] {
            let (_, body) = backup_reply(Ok(outcome));
            assert_eq!(body["success"], false);
        }
    }

    fn account(email: Option<&str>) -> GoogleAccountSafe {
        GoogleAccountSafe {
            id: 1,
            email: email.map(str::to_owned),
            display_name: None,
            picture_url: None,
            calendar_id: None,
            calendars: Vec::new(),
            is_primary: true,
            needs_reauth: false,
        }
    }

    #[test]
    fn google_is_one_account_per_user() {
        // 未連携なら通す。
        assert!(may_link_google(&[], Some("a@example.com")));
        assert!(may_link_google(&[], None));
        // 同じアカウントの再認可は通す。別アカウント・email 不明は断る。
        let have = [account(Some("a@example.com"))];
        assert!(may_link_google(&have, Some("a@example.com")));
        assert!(!may_link_google(&have, Some("b@example.com")));
        assert!(!may_link_google(&have, None));
    }

    #[test]
    fn oauth_landing_stays_under_admin_prefix() {
        // #34: ルート "/" は PWA 用に予約されたため、コールバック結果は管理画面 SPA
        // （Bot 統合管理タブ）へ着地させる。ADMIN_PREFIX とズレたら resolveRoute が拾えず
        // 症状5（連携結果が表示されない）が再発するため固定文字列で凍結する。
        assert_eq!(
            oauth_landing("oauth=success"),
            "/manage/integrated/accounts?oauth=success"
        );
        assert_eq!(
            oauth_landing("oauth=error&msg=invalid_state"),
            "/manage/integrated/accounts?oauth=error&msg=invalid_state"
        );
    }

    #[test]
    fn redirect_uri_parity() {
        // base_url があれば末尾スラッシュを除去して使う。
        assert_eq!(
            build_redirect_uri(Some("https://yuuka.example/"), Some("evil.example")).as_deref(),
            Some("https://yuuka.example/api/settings/google/oauth/callback")
        );
        // base_url 無し + localhost Host → http で構築。
        assert_eq!(
            build_redirect_uri(None, Some("localhost:3000")).as_deref(),
            Some("http://localhost:3000/api/settings/google/oauth/callback")
        );
        assert_eq!(
            build_redirect_uri(None, Some("127.0.0.1")).as_deref(),
            Some("http://127.0.0.1/api/settings/google/oauth/callback")
        );
        // base_url 無し + 非 localhost Host → 拒否（攻撃者 Host 偽装防止）。
        assert_eq!(build_redirect_uri(None, Some("attacker.example")), None);
        assert_eq!(build_redirect_uri(None, None), None);
    }
}
