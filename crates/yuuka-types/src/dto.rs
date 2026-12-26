//! 代表 wire DTO（§10.2・§12.2 の凍結契約3）。
//!
//! **機密フェイルクローズは構造で保証**する: `*_encrypted` / `*_iv` / `*_tag` /
//! `salt` 等の機密列を DTO の**フィールドに存在させない**。
//! → ts-rs 生成 TS にも現れず、成功レスポンス経由の漏洩が型的に不可能になる（R-13）。
//!
//! Phase 0 では代表 DTO のみ凍結し、生成器（xtask gen-types）と単一真実源の仕組みを確立する。
//! 各ドメインの網羅 DTO は Phase 1 で該当クレートが `yuuka-types` に追加する。

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// ユーザーロール。生成 TS では `"user" | "admin"` のユニオンになる。
///
/// `Deserialize` も導出（Redis セッション値 `{"role":"user"|"admin"}` の読取に使う）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export_to = "generated/")]
pub enum Role {
    User,
    Admin,
}

impl Role {
    /// `users.role`（`'user'`/`'admin'`）を [`Role`] へ（大小無視・未知は `User`・Node の `|| "user"` 相当）。
    #[must_use]
    pub fn from_db(raw: &str) -> Self {
        if raw.eq_ignore_ascii_case("admin") {
            Self::Admin
        } else {
            Self::User
        }
    }
}

/// セッションユーザー（`GET /api/me` の `user`）。既存フロントは camelCase。
///
/// 機密（トークン・鍵）は含めない。表示に必要な最小フィールドのみ。
/// Redis セッション値のシリアライズ（§11.3・`{"discordId","username","role"}` camelCase）
/// と往復するため `Serialize`/`Deserialize` の両方を導出する。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "generated/")]
pub struct SessionUser {
    // 利用者 ID（`users.id`・不透明な文字列）。送受信の名前は、配布済みのデスクトップクライアントと
    // Redis に残るセッション値に合わせて `discordId` のまま据え置く（docs/design/optional_discord.md §4.3）。
    #[serde(rename = "discordId")]
    pub user_id: String,
    pub username: String,
    pub role: Role,
}

/// `GET /api/me` のペイロード本体（`Envelope<MeData>` で `{success, user, ...}` に flatten）。
///
/// 既存 Node レスポンス `{success:true, user, privacyPolicyUrl, termsUrl}` に一致させる。
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export_to = "generated/")]
pub struct MeData {
    pub user: SessionUser,
    /// Node は `publicLegalUrls()` で既定 `""` を**常に emit**する（常在キー）。
    /// wire parity のため `Option` ではなく `String`（未設定は空文字）。
    pub privacy_policy_url: String,
    pub terms_url: String,
}

/// Bot の要約ビュー（`botViewSchema` 相当の抜粋）。既存フロントは snake_case。
///
/// **機密トークン/APIキーの暗号文は含めない**（構造的フェイルクローズ）。
/// 露出してよい存在フラグ（`has_token` 等）のみで機密の有無を表す。
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export_to = "generated/")]
pub struct BotSummary {
    pub id: String,
    pub user_id: String,
    pub name: String,
    pub has_token: bool,
    pub has_gemini_key: bool,
    pub running: bool,
    pub connected: bool,
}
