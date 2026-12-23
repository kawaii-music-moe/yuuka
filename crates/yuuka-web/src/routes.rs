//! ルートハンドラ（Phase 1 増分1: `/api/me` のみ。以降の増分で拡張）。

use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::params;
use yuuka_db::query_opt;
use yuuka_types::{Envelope, MeData, Role, SessionUser};

use crate::auth::AuthenticatedUser;
use crate::error::{not_found, ApiError};
use crate::state::AppState;

/// `GET /api/legal`（認証なし）。規約・ポリシーのリンク先と、運営者の表示名・連絡先を返す。
pub async fn legal(State(state): State<AppState>) -> Response {
    let (privacy_policy_url, terms_url) = crate::settings::public_legal_urls(&state).await;
    Json(serde_json::json!({
        "success": true,
        "operatorName": state.config.operator_name,
        "operatorContact": state.config.operator_contact,
        "privacyPolicyUrl": privacy_policy_url,
        "termsUrl": terms_url,
    }))
    .into_response()
}

/// `GET /api/me`（auth: user）。認証済みユーザーと規約 URL を返す。
///
/// セッション解決後に **SQLite を再取得**して最新の username/role を返し、ユーザーが消失して
/// いれば **404**（Node `authRoutes.ts` `/api/me` `getUserByDiscordId` parity）。成功時形状は
/// Node の `{ success:true, user, privacyPolicyUrl, termsUrl }` に一致（`Envelope<MeData>`）。
/// 未認証は extractor が 401、DB 障害は `ApiError`（BUSY=502 / その他 500）へ写像する。
pub async fn me(user: AuthenticatedUser, State(state): State<AppState>) -> Response {
    let discord_id = user.0.user_id.clone();

    // Node は毎回 users を引き直す（セッション JSON のスナップショットを信頼しない）。
    let lookup_id = discord_id.clone();
    let row: Option<(String, String)> = match state
        .db
        .read
        .read(move |conn| {
            query_opt(
                conn,
                "SELECT username, role FROM users WHERE id = ?1",
                params![lookup_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )
        })
        .await
    {
        Ok(row) => row,
        Err(e) => return ApiError::from(e).into_response(),
    };

    let Some((username, role)) = row else {
        // ユーザー消失 → 404（Node と同一メッセージ・`{success:false,message}`）。
        return not_found("ユーザーが見つかりません。");
    };

    // legal URL は system_settings（admin 保存値）を優先し、無ければ config へ（Node publicLegalUrls）。
    let (privacy_policy_url, terms_url) = crate::settings::public_legal_urls(&state).await;
    Json(Envelope::ok(MeData {
        // DB 最新値で返す（role は DB 権威・Node の `user.role || "user"` 相当）。
        user: SessionUser {
            user_id: discord_id,
            username,
            role: Role::from_db(&role),
        },
        privacy_policy_url,
        terms_url,
    }))
    .into_response()
}
