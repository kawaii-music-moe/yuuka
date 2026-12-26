//! `/api/client/*`（PWA）の wire DTO — Node `clientRoutes.ts` の応答形状と 1:1（camelCase・
//! `clients/pwa/src/api/contracts.ts` が唯一の契約）。
//!
//! 一般ダッシュボード（`yuuka-todo`/`yuuka-finance`/`yuuka-schedule` 等）の snake_case
//! クリーンビュー・`Envelope<T>` 包みとは**別の契約**のため、ここに独立した DTO を持つ
//! （PWA は Envelope を知らない・`id` は文字列）。ts-rs は使わない（PWA は手書き TS 契約を
//! 正としており、`generated/` へ二重に真実を持たせない）。

use serde::{Deserialize, Serialize};

/// `GET /api/client/status`。
#[derive(Debug, Clone, Serialize)]
pub struct StatusView {
    pub status: &'static str,
    pub service: &'static str,
    #[serde(rename = "checkedAt")]
    pub checked_at: String,
}

/// `GET`/`PUT /api/client/settings`（`AgentSettings`）。
///
/// 全フィールドが永続化された値を反映する（issue #39: Node 版が返していた固定値の
/// `maxTokens`/`temperature` は保存先が無く UI 上の偽装だったため、オーナー判断で API・UI から
/// 削除した）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub google_connected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub google_account: Option<String>,
    pub model: String,
    pub persona: String,
}

/// `PUT /api/client/settings` の body。
///
/// 旧 PWA（キャッシュ済みの古い bundle）は `maxTokens`/`temperature` を含む `AgentSettings` 全体を
/// PUT する。ここには対応フィールドを持たず、`#[serde(deny_unknown_fields)]` も付けないため、
/// それらのキーは黙って無視される（400 にはならない＝旧クライアントの保存を壊さない）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SettingsUpdate {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub persona: Option<String>,
}

/// `GET`/`PUT /api/client/shared-note`（`SharedNote`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedNoteView {
    pub id: &'static str,
    pub title: String,
    pub body: String,
    pub updated_at: String,
}

/// `PUT /api/client/shared-note` の body。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SharedNoteUpdate {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
}

/// `GET`/`POST`/`PATCH /api/client/todos*`（`Todo`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoView {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due_date: Option<String>,
    pub completed: bool,
    pub list: String,
}

/// `POST /api/client/todos` の body。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewTodoInput {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, rename = "dueDate")]
    pub due_date: Option<String>,
    #[serde(default)]
    pub list: Option<String>,
}

/// `POST /api/client/calendar/events` の body。日時はブラウザのローカル暦（`YYYY-MM-DDTHH:MM`・
/// `<input type="datetime-local">` の値そのまま）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewCalendarEventInput {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, rename = "startsAt")]
    pub starts_at: Option<String>,
    #[serde(default, rename = "endsAt")]
    pub ends_at: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

/// `PATCH /api/client/todos/:id` の body。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct TodoPatch {
    #[serde(default)]
    pub completed: Option<bool>,
}

/// `GET /api/client/calendar/events` の 1 件（`CalendarEvent`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalendarEventView {
    pub id: String,
    pub title: String,
    pub starts_at: String,
    pub ends_at: String,
    /// Node 互換（生の Google カレンダー ID または `"Personal"`）。既存クライアント契約を壊さない。
    pub calendar: String,
    /// 人間可読ラベル（issue #47）。`calendar` を置き換えず追加する新フィールド（現行 PWA
    /// クライアント（PR #63 時点）は未消費・将来の表示改善用）。
    pub calendar_name: String,
    pub color: &'static str,
}

/// `GET /api/client/finance/summary`（`FinanceSummary`）。
#[derive(Debug, Clone, Serialize)]
pub struct FinanceSummaryView {
    pub income: i64,
    pub expense: i64,
    pub balance: i64,
    pub month: String,
}

/// `GET`/`POST /api/client/finance/transactions` の 1 件（`Transaction`）。
#[derive(Debug, Clone, Serialize)]
pub struct TransactionView {
    pub id: String,
    pub date: String,
    pub category: String,
    pub description: String,
    pub amount: i64,
    pub kind: String,
}

/// `POST /api/client/finance/receipt` の body（レシート画像の読み取り・登録はしない）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ReceiptScanInput {
    #[serde(default, rename = "imageBase64")]
    pub image_base64: Option<String>,
    #[serde(default, rename = "mimeType")]
    pub mime_type: Option<String>,
}

/// `POST /api/client/finance/transactions` の body。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct NewTransactionInput {
    #[serde(default)]
    pub amount: Option<serde_json::Value>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
}

/// `POST /api/client/chat/messages` の body（issue #41）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatSendInput {
    #[serde(default)]
    pub content: Option<String>,
    /// 添付（画像・音声・動画・PDF 等）。本文が空でも添付があれば送信できる。
    #[serde(default)]
    pub attachments: Vec<ChatAttachmentInput>,
    /// 返信先の発言の id（[`ChatMessageView::id`]）。返信でなければ省く。
    #[serde(default, rename = "replyToId")]
    pub reply_to_id: Option<String>,
}

/// チャット送信の添付 1 件（base64）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ChatAttachmentInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default, rename = "mimeType")]
    pub mime_type: Option<String>,
    #[serde(default, rename = "dataBase64")]
    pub data_base64: Option<String>,
}

/// `POST /api/client/chat/messages` の応答（issue #41 PR #75 レビュー・P1: 非同期配信）。
///
/// 重いターン本体はバックグラウンドで実行するため `202 Accepted` を即座に返す（同期 `fetch` で
/// 180 秒待つ旧設計だとリバースプロキシのタイムアウトが先に来て JSON 504 すら届かない問題の解消）。
/// クライアントは `sinceId` を起点に `GET /api/client/chat/messages` をポーリングし、
/// `id > sinceId` のアシスタント応答（`role:"agent"`）が現れたら完了とみなす（詳細は
/// `routes.rs` の `chat_send` ハンドラ doc 参照）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSendAccepted {
    /// 常に `"pending"`（将来 SSE 等を足す余地のため文字列で固定）。
    pub status: &'static str,
    /// この送信より前の直近 `message_logs.id`（文字列化・`ChatMessageView::id` と型を揃える）。
    /// ポーリングはこの値より大きい `id` を持つ `role:"agent"` の出現を待つ。
    pub since_id: String,
    /// 保存したこの発言の id（クライアントが送信中の仮の id と置き換え、すぐ返信先に選べるようにする）。
    pub message_id: String,
}

/// `GET /api/client/chat/activity`（応答待ちの間に「〇〇が入力中...」「〇〇が△△を呼び出し中...」を出す）。
///
/// 進行中のターンが無ければ `state: "idle"`。受理直後〜最初の生成中は `"thinking"`、ツール実行中は
/// `"tool"`（`tool` にツール名）、ツール結果を受けて返答を生成している間は `"writing"`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatActivityView {
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
}

/// `POST /api/client/chat/cancel`（応答待ちのターンの取り消し）。`cancelled` は取り消すターンがあったか。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChatCancelView {
    pub cancelled: bool,
}

/// `GET /api/client/chat/messages` の 1 件（`ChatMessage`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessageView {
    pub id: String,
    /// `"user" | "agent"`。
    pub role: &'static str,
    pub content: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub references: Option<Vec<ChatReferenceView>>,
    /// リッチ埋め込み（issue #41 PR #75 レビュー・P2）。無ければ省略（配列を送らない＝旧クライアント
    /// 互換）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub embeds: Vec<ChatEmbedView>,
    /// ファイル添付（issue #41 PR #75 レビュー・P2）。実バイトは `url` の認証済みエンドポイントへ。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<ChatFileView>,
    /// リマインド・予定などの「お知らせ」をチャットにも残したもの（`role` は `"agent"`）。チャットの返信では
    /// ないので、応答待ちの完了とみなさない。お知らせでなければ省略（旧クライアント互換）。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub notification: bool,
    /// 返信先の発言（引用表示用）。返信でない・返信先がもう無いときは省略。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<ChatReplyToView>,
}

/// [`ChatMessageView::reply_to`]。
#[derive(Debug, Clone, Serialize)]
pub struct ChatReplyToView {
    pub id: String,
    /// `"user" | "agent"`。
    pub role: &'static str,
    /// 本文の先頭（長いものは途中まで）。
    pub content: String,
}

/// [`ChatMessageView::embeds`] の 1 件（`yuuka_discord::RichEmbed` の wire 表現・camelCase）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEmbedView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// 0xRRGGBB。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<ChatEmbedFieldView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer: Option<String>,
}

/// [`ChatEmbedView::fields`] の 1 件。
#[derive(Debug, Clone, Serialize)]
pub struct ChatEmbedFieldView {
    pub name: String,
    pub value: String,
    pub inline: bool,
}

/// [`ChatMessageView::files`] の 1 件（issue #41 PR #75 レビュー・P2）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFileView {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    /// `GET /api/client/chat/attachments/:id`（認証必須・所有者スコープ）。
    pub url: String,
}

/// [`ChatMessageView::references`] の 1 件（`ChatReference`）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatReferenceView {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub title: String,
    pub description: String,
    pub href: &'static str,
    /// 何をした記録か（「予定を登録」等）。画面を開くだけのカードでは省略。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<&'static str>,
    /// 記録の日付（`YYYY-MM-DD`・ローカル暦日）。開いた画面をその日に合わせるのに使う。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

/// 汎用エラー応答（Node `sendJson(res, code, { message })` パリティ）。
#[derive(Debug, Clone, Serialize)]
pub struct MessageBody {
    pub message: String,
}

impl MessageBody {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Bot の読み上げの声の 1 件（`/api/bots/voices`・`/api/client/voice`。話者条件の本体は含めない）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceView {
    pub id: String,
    pub name: String,
    /// 話し方の指定（Irodori-TTS のキャプション）。空なら指定なし。
    pub caption: String,
    /// `sample`（声のサンプルから）か `design`（キャプションと声の番号から）。
    pub source: String,
    /// 元にした音声の長さ（秒）。
    pub seconds: f64,
    /// 話者条件を作ったモデルの系統（モデルを差し替えたら一致しない声は使えない）。
    pub speaker_model: String,
    pub tokens: i64,
    pub mask: Vec<bool>,
    /// その Bot の読み上げに使う声か（Bot ごとに高々 1 つ）。
    pub active: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// `POST /api/bots/voices` の body。`stateBase64` は f32（リトルエンディアン）の tokens × 768。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceCreateInput {
    pub name: String,
    #[serde(default)]
    pub caption: String,
    pub source: String,
    #[serde(default)]
    pub seconds: f64,
    pub speaker_model: String,
    pub mask: Vec<bool>,
    pub state_base64: String,
    /// 保存と同時に読み上げに使う声にする。
    #[serde(default)]
    pub active: bool,
}

/// `PATCH /api/bots/voices/{id}` の body（指定した項目だけ変える）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VoicePatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub caption: Option<String>,
    /// `true` で読み上げに使う声にする（他の声の選択は外れる）・`false` で選択を外す。
    #[serde(default)]
    pub active: Option<bool>,
}
