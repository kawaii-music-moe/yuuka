//! Discord 層の外部依存を表す**注入ポート（トレイト）**と provider 中立 DTO（§8.1・§8.3）。
//!
//! `yuuka-discord` は twilight トランスポート＋テナント監督に徹し、以下は**呼び出し側が実装して
//! 注入する**（現行 `src/bot.ts` が `gemini.ts`/`services/*`/`db/*` を直接 import していた依存を、
//! テスト可能なトレイト境界へ反転させる）。gemini の [`GenerateBackend`]・web の [`AuthBackend`] と
//! 同じ規律：本番は実装を注入し、テストは fake を注入してネットワーク無しで意味論を検証する。
//!
//! - [`TurnProcessor`]  — ターン処理（現行 `processMessage`/`processGuildMessage`/
//!   `processBotDmMessage`/`parseReceipt`）。オーケストレーション本体は Phase 4 で実装される。
//! - [`BotDirectory`]   — Bot メタデータ・アクセス判定・トークン復号・プロフィール同期
//!   （現行 `db/botRepo`/`db/botAttributesRepo`/`db/userRepo`/`services/botCapabilities`）。
//! - [`MembershipService`] — 利用申請・共有招待・ペルソナインポート（ボタンフロー、
//!   現行 `services/memberRequest`/`db/botRepo`/`db/personaRepo`）。
//! - [`RateLimiter`]    — レート制限（現行 `services/botRateLimit`）。
//! - [`TurnDelivery`]   — 重い処理の一時応答／最終配信ハンドル（現行 `TurnAsyncDelivery`）。
//!   これは**本クレートが実装して processor へ渡す**方向のポート（notifier 相当は本クレートの
//!   Messenger が担う）。

use std::sync::Arc;

use async_trait::async_trait;
use yuuka_core::{BotId, DiscordUserId, GuildId, UserId};

// ─── 共通 DTO ────────────────────────────────────────────────────────────────

/// base64 埋め込みメディア（画像・音声）。現行 `ChatMessage.imageData`/`audioData` 相当。
#[derive(Debug, Clone)]
pub struct InlineMedia {
    /// base64 エンコード済みデータ。
    pub data_base64: String,
    /// MIME（`image/jpeg` / `audio/ogg` 等・`;` 以降は除去済み）。
    pub mime_type: String,
}

/// ターン処理への入力（現行 `ChatMessage`）。
#[derive(Debug, Clone, Default)]
pub struct IncomingChat {
    /// 本文（メンション除去・返信先プレフィックス結合済み）。
    pub text: String,
    /// 添付画像（あれば）。
    pub image: Option<InlineMedia>,
    /// 添付音声（あれば）。
    pub audio: Option<InlineMedia>,
    /// その他の添付（PWA チャットの画像・音声・動画・PDF 等・複数可）。`image`/`audio` と同じく
    /// 直近のユーザー発言へ inline data として渡す。
    pub attachments: Vec<InlineMedia>,
    /// Current speaker-owned attachments eligible for an explicit timeline save.
    pub timeline_attachments: Vec<yuuka_core::tool::ConversationAttachment>,
    /// 受信 Discord メッセージ ID（会話ログ永続化用）。
    pub discord_msg_id: Option<String>,
    /// 返信元 Discord メッセージ ID（返信チェーン解決用）。
    pub reply_to_msg_id: Option<String>,
    /// Discord から取得した返信元チェーン（R08・古い順・受信チャンネル内・上限 8 件）。engine は会話ログ
    /// から復元したチェーンとメッセージ ID で重複を除いて合わせ、systemInstruction と想起クエリへ使う。
    pub reply_chain: Vec<ReplyAncestor>,
    /// 受信チャンネル ID（ギルドコンテキストのチャンネル分離用・V19）。
    pub channel_id: Option<String>,
}

/// 返信元チェーンの 1 件（R08）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyAncestor {
    /// 元メッセージの ID。Discord のメッセージ ID（時刻順の snowflake）か、Discord の ID を持たない
    /// 会話ログの行は `log:<id>`。取得元をまたいだ重複除去と時系列の並べ替えに使う。
    pub message_id: String,
    /// `[発言者] 本文`（1200 文字まで）。
    pub text: String,
}

/// 発話者（現行 `speaker { userId, displayName }`）。
#[derive(Debug, Clone)]
pub struct Speaker {
    pub user_id: UserId,
    pub display_name: String,
}

/// Bot プレゼンス状態（現行 `setBotStatus` の 3 値 + ツール実行中）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BotStatus {
    /// 考え中（dnd + カスタムアクティビティ）。
    Thinking,
    /// 書き込み中（online + カスタムアクティビティ）。
    Writing,
    /// ツール（関数）を実行中。値はツール名。PWA/Android の進捗表示（「〇〇が△△を呼び出し中...」）用で、
    /// Discord プレゼンスと WS `status` フレームはこれを送らない（従来どおり考え中/書き込み中のまま）。
    CallingTool(String),
    /// 待機（online・アクティビティ無し）。
    Idle,
}

/// プレゼンス通知シンク（processor へ渡す・現行 `statusCallback`）。
pub type StatusSink = Arc<dyn Fn(BotStatus) + Send + Sync>;

/// ターン処理の結果（現行 `ProcessResult`）。provider 中立。
#[derive(Debug, Clone, Default)]
pub struct TurnReply {
    /// Persisted reply ID, usable as a later reply target (e.g. `log:123`).
    pub message_id: Option<String>,
    /// 最終テキスト（空かつ embeds/files 無しなら「応答なし＝黙殺」）。
    pub text: String,
    /// リッチ埋め込み（現行 `embeds`）。
    pub embeds: Vec<RichEmbed>,
    /// ファイル添付（グラフ PNG 等・現行 `files`）。
    pub files: Vec<FileAttachment>,
    /// 対話コンポーネント（action row・現行 `components`）。
    pub components: Vec<ActionRow>,
    /// 重い処理を非同期化したため text は一時応答で最終は別途配信される（現行 `deferred`）。
    pub deferred: bool,
}

impl TurnReply {
    /// テキストのみの結果。
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// テキストも埋め込みもファイルも無い＝黙殺すべき空応答か（現行 `!text && embeds.length===0 && files.length===0`）。
    #[must_use]
    pub fn is_silent(&self) -> bool {
        self.text.is_empty() && self.embeds.is_empty() && self.files.is_empty()
    }
}

/// ファイル添付（現行 `{ attachment: Buffer, name }`）。
#[derive(Debug, Clone)]
pub struct FileAttachment {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// リッチ埋め込みの provider 中立記述（reply 層で twilight `Embed` へ写像）。
///
/// `Serialize`/`Deserialize`（camelCase）は issue #41 PR #75 レビューで追加: PWA チャット送信
/// （`yuuka-client-api`）が `secretary_turn_pwa` の埋め込みを `message_logs.rich_content` へ JSON で
/// 永続化し、履歴取得時に読み戻すために使う（Discord 経路は twilight へ直接写像するだけで
/// シリアライズを使わない・PWA 専用の利用）。
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RichEmbed {
    pub title: Option<String>,
    pub description: Option<String>,
    /// 0xRRGGBB。
    pub color: Option<u32>,
    pub fields: Vec<EmbedField>,
    pub footer: Option<String>,
}

/// 埋め込みフィールド（`RichEmbed` 参照）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EmbedField {
    pub name: String,
    pub value: String,
    pub inline: bool,
}

/// ボタン行の provider 中立記述（reply/interaction 層で twilight `Component` へ写像）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActionRow {
    pub buttons: Vec<Button>,
}

/// ボタン（現行 `ButtonBuilder`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Button {
    /// `action:id:extra` 形式の custom_id。
    pub custom_id: String,
    pub label: String,
    pub style: ButtonStyle,
}

/// ボタンスタイル（現行 `ButtonStyle`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Success,
    Danger,
}

/// 送信先（現行 notifier `NotifyTarget`）。
#[derive(Debug, Clone)]
pub enum DeliverTarget {
    /// DM（userId を使う）。
    Dm,
    /// チャンネル（channel id）。
    Channel(String),
}

// ─── TurnDelivery（本クレートが実装 → processor へ渡す） ────────────────────────

/// 重い処理ターンの非同期配信ハンドル（現行 `TurnAsyncDelivery`）。
///
/// 本クレートの `FlowDelivery` が実装し、[`TurnProcessor`] の各メソッドへ渡す。processor は実行時に
/// 重い処理を検知したら [`on_interim`](Self::on_interim) で一時応答し、事前予測で非同期化した
/// ターンは完了後に [`deliver_final`](Self::deliver_final) で配信する。配信先（DM/チャンネル）は
/// メッセージ受信時に確定するため実装が保持し、引数には取らない（現行 `deliverFinal(payload)` と同じ）。
#[async_trait]
pub trait TurnDelivery: Send + Sync {
    /// 実行時に重い処理を検知した際の一時応答（「入力中…」を止める用途も兼ねる）。
    async fn on_interim(&self, text: String);

    /// 事前予測で非同期化したターンの最終結果を、完了後に配信する。
    async fn deliver_final(&self, reply: TurnReply);

    /// 生成中の本文を逐次表示する配信先か。`true` のときだけ processor は本文を
    /// [`on_partial_text`](Self::on_partial_text) へ流し、流し始めたら途中応答へ切り替えない
    /// （流れている本文が進み具合の表示を兼ねる）。既定は `false`（従来どおり途中応答を返す）。
    fn shows_partial_text(&self) -> bool {
        false
    }

    /// 生成中の本文（ここまでに届いた全体）を逐次表示する。生成のコールバックから同期で呼ぶため、送信・
    /// 編集は実装が裏で行う。[`shows_partial_text`](Self::shows_partial_text) が `false` なら呼ばれない。
    fn on_partial_text(&self, _text: &str) {}
}

/// ユーザーへの通知配信（現行 `services/notifier.sendToUser`）。本クレートの Messenger が実装し、
/// services/WS など上位層へ注入して使わせる（リマインド・日報等の共通配信基盤）。
#[async_trait]
pub trait Notifier: Send + Sync {
    /// ユーザーへ配信する（`bot_id` 本人のクライアントで届け、使えなければ既定 Bot へは回さず `false`）。
    /// 送信成功なら `true`（現行 `sendToUser` の戻り）。
    async fn send_to_user(
        &self,
        user_id: &UserId,
        reply: TurnReply,
        target: DeliverTarget,
        bot_id: &BotId,
    ) -> bool;
}

// ─── TurnProcessor（オーケストレーション・Phase 4 実装） ────────────────────────

/// ターン処理エラー（processor 内部失敗）。呼び出し側はこれを受けて定型エラー文面を返す
/// （現行 bot.ts の try/catch → 「処理中にエラーが発生しました」に相当）。握り潰さない。
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum TurnError {
    /// quota 超過（LLM を呼ばず、チャネル固有の応答へ変換する）。
    #[error("{0:?}")]
    RateLimited(RateExceeded),
    /// 上流（Gemini/synapse 等）障害。
    #[error("turn processing failed: {0}")]
    Failed(String),
}

/// ターン処理（現行 `gemini.ts` の 3 経路＋レシート）。
///
/// **本クレートはこの結果を Discord へ配信するだけ**で、systemInstruction 組立・シナプス想起・
/// ターンプランナー・会話ログ保存といったオーケストレーションは実装側（Phase 4 の gemini 上位層）の
/// 責務（§8.2 の役割分担）。個別失敗は [`TurnError`] で返し、呼び出し側が定型応答へ縮退する。
#[async_trait]
pub trait TurnProcessor: Send + Sync {
    /// 秘書経路（現行 `processMessage`）。DM・ギルド双方の秘書 Bot が使う。
    async fn process_secretary(
        &self,
        bot_id: &BotId,
        user_id: &UserId,
        msg: IncomingChat,
        status: StatusSink,
        delivery: Arc<dyn TurnDelivery>,
    ) -> Result<TurnReply, TurnError>;

    /// 秘書のレシート画像経路（現行 `parseReceipt`）。`image` はレシート候補の画像、`msg` は同じ
    /// メッセージのキャプション（`text`・空なら指示なし）・本人添付の保存候補（`timeline_attachments`）・
    /// 会話ログの紐づけ（`discord_msg_id`/`reply_to_msg_id`/`channel_id`/`reply_chain`）。`msg.image` は使わない。
    async fn parse_receipt(
        &self,
        bot_id: &BotId,
        user_id: &UserId,
        image: InlineMedia,
        msg: IncomingChat,
        status: StatusSink,
        delivery: Arc<dyn TurnDelivery>,
    ) -> Result<TurnReply, TurnError>;

    /// 汎用モード・ギルド経路（現行 `processGuildMessage`）。
    async fn process_guild(
        &self,
        bot_id: &BotId,
        guild_id: &GuildId,
        speaker: Speaker,
        msg: IncomingChat,
        status: StatusSink,
        delivery: Arc<dyn TurnDelivery>,
    ) -> Result<TurnReply, TurnError>;

    /// 汎用モード・owner DM 経路（現行 `processBotDmMessage`）。
    async fn process_bot_dm(
        &self,
        bot_id: &BotId,
        speaker: Speaker,
        msg: IncomingChat,
        status: StatusSink,
        delivery: Arc<dyn TurnDelivery>,
    ) -> Result<TurnReply, TurnError>;
}

// ─── BotDirectory（Bot メタデータ・アクセス判定） ──────────────────────────────

/// Bot レコード（現行 `botRepo.getBotById` の必要フィールド射影）。
#[derive(Debug, Clone)]
pub struct BotRecord {
    pub id: BotId,
    /// オーナー（現行 `bot.user_id`）。DM は owner のみ応答・暗黙メンバー。
    pub owner_id: UserId,
    pub name: String,
    /// 停止処分中（現行 `isBotSuspended`）。起動しない。
    pub suspended: bool,
    /// オーナーが手動停止（現行 `bot.stopped === 1`）。自動起動しない。
    pub stopped: bool,
    /// 推奨ペルソナ ID（共有承認後のインポート確認）。
    pub recommended_persona_id: Option<i64>,
    /// 汎用モード（ギルド常駐アシスタント）か（現行 `isGuildAssistantBot` = `!has("secretary")`）。
    pub is_guild_assistant: bool,
    /// Bot 専用 Gemini キーが有効か（現行 `getBotGenAI(botId) != null`）。汎用モードで未設定なら応答しない。
    pub has_gemini_key: bool,
}

/// Bot メタデータ・アクセス判定・トークン・プロフィール（現行 `db/botRepo`/`botAttributesRepo`/
/// `userRepo`/`botCapabilities`）。全て `user_id` をデータ分離キーに通す。
#[async_trait]
pub trait BotDirectory: Send + Sync {
    /// Bot を引く（現行 `getBotById`）。
    async fn get_bot(&self, bot_id: &BotId) -> Option<BotRecord>;

    /// 全 Bot（起動時の一括起動・現行 `listAllBots`）。
    async fn list_all_bots(&self) -> Vec<BotRecord>;

    /// ユーザーがアクセス可能な Bot（オーナー＋共有 active・現行 `listBotsForUser`）。
    async fn list_bots_for_user(&self, user_id: &UserId) -> Vec<BotId>;

    /// 復号済み Discord トークン（現行 `getDecryptedDiscordToken`）。無ければ None。
    async fn decrypt_token(&self, bot_id: &BotId) -> Option<secrecy::SecretString>;

    /// Discord プロフィール（名前・アバター・discord user id）を DB へ同期（現行 `updateBotDiscordProfile`）。
    async fn update_profile(
        &self,
        bot_id: &BotId,
        username: &str,
        avatar_url: &str,
        discord_user_id: &str,
    );

    /// Web 登録済みユーザーか（現行 `isRegisteredUser`）。秘書経路は登録ユーザーのみ応答。
    async fn is_registered_user(&self, user_id: &UserId) -> bool;

    /// Discord ユーザーを Yuuka の利用者 ID に直す（docs/design/optional_discord.md §3.2）。
    ///
    /// 連携している利用者がいればその ID。いなければ、未登録の Discord ユーザーとして扱える値を返す
    /// （既定は Discord ID をそのまま使う。利用申請・メンバー判定は Discord ID で行うため）。
    async fn user_for_discord(&self, discord: &DiscordUserId) -> UserId {
        crate::identity::identity_user(discord)
    }

    /// 利用者が連携している Discord ユーザー。未連携なら `None`（DM・チャンネルへは送れない）。
    /// 既定は利用者 ID をそのまま Discord ID とみなす。
    async fn discord_for_user(&self, user_id: &UserId) -> Option<DiscordUserId> {
        crate::identity::identity_discord(user_id)
    }

    /// 利用メンバーか（現行 `isBotMember`。owner は呼び出し側で暗黙メンバー扱い）。
    async fn is_bot_member(&self, bot_id: &BotId, guild_id: &GuildId, user_id: &UserId) -> bool;

    /// 許可ギルドか（現行 `isGuildAllowed`。未許可は応答も記録もしない）。
    async fn is_guild_allowed(&self, bot_id: &BotId, guild_id: &GuildId) -> bool;

    /// 有効化チャンネルか（メンション不要で応答する・Rust 新機能）。DM/未登録は false。
    async fn is_channel_enabled(
        &self,
        bot_id: &BotId,
        guild_id: &GuildId,
        channel_id: &str,
    ) -> bool;

    /// 発言禁止チャンネルか（メンション/返信があっても応答しない・Rust 新機能）。DM/未登録は false。
    async fn is_channel_muted(&self, bot_id: &BotId, guild_id: &GuildId, channel_id: &str) -> bool;

    /// 保有ロールのいずれかが許可ロールか（現行 `isAnyRoleAllowed`）。
    async fn is_any_role_allowed(
        &self,
        bot_id: &BotId,
        guild_id: &GuildId,
        role_ids: &[String],
    ) -> bool;
}

// ─── MembershipService（ボタンフロー） ────────────────────────────────────────

/// 利用申請の可否（現行 `memberRequest` の decision）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberDecision {
    Approved,
    Rejected,
}

/// 利用申請 submit の結果（現行 `submitMemberRequest` の `{ ok, message }` + owner 宛 DM 用の id）。
#[derive(Debug, Clone, Default)]
pub struct SubmitOutcome {
    pub ok: bool,
    /// 失敗時のユーザー向けメッセージ（ok 時は空でよい）。
    pub message: String,
    /// 承認 DM の宛先オーナー（Node `sendMemberRequestDM` の ownerId）。ok 時のみ。
    pub owner_id: Option<String>,
    /// Bot 表示名（DM 本文）。ok 時のみ。
    pub bot_name: Option<String>,
    /// 申請 ID（承認/却下ボタンの custom_id）。ok 時のみ。
    pub request_id: Option<i64>,
}

/// 申請可否操作の結果（現行 `decideMemberRequestById` の `{ ok, message? }` + 決定した申請）。
#[derive(Debug, Clone, Default)]
pub struct DecisionOutcome {
    pub ok: bool,
    pub message: String,
    /// 決定した申請（受付 DM を決定済みの embed へ編集する材料）。ok 時のみ。
    pub request: Option<DecidedRequest>,
}

/// 決定した利用申請（オーナー宛の受付 DM を決定済みの embed へ編集する材料）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecidedRequest {
    pub decision: MemberDecision,
    pub bot_name: String,
    /// 申請者の Discord ユーザー ID。
    pub applicant_id: String,
    /// 申請時に Discord から解決した申請者名（Web 経由の申請・記録前の申請は `None`）。
    pub applicant_label: Option<String>,
    pub guild_id: String,
    /// 申請時に Discord から解決したギルド名（同上）。
    pub guild_label: Option<String>,
    /// 申請メッセージ（Web 経由の申請のみ）。
    pub note: Option<String>,
}

impl DecidedRequest {
    /// 受付 DM を置き換える決定済みの embed（Discord ボタン・Web のどちらで決定しても同じ表示にする）。
    #[must_use]
    pub fn embed(&self) -> RichEmbed {
        let (title, color) = match self.decision {
            MemberDecision::Approved => ("✅ 利用申請が承認されました", 0x57_F2_87),
            MemberDecision::Rejected => ("🚫 利用申請が却下されました", 0xED_42_45),
        };
        let field = |name: &str, value: String, inline: bool| EmbedField {
            name: name.to_owned(),
            value,
            inline,
        };
        let mut fields = vec![
            field("Bot", self.bot_name.clone(), true),
            field(
                "申請者",
                self.applicant_label
                    .clone()
                    .unwrap_or_else(|| format!("<@{}>", self.applicant_id)),
                true,
            ),
            field(
                "ギルド",
                self.guild_label
                    .clone()
                    .unwrap_or_else(|| self.guild_id.clone()),
                true,
            ),
        ];
        if let Some(note) = &self.note {
            fields.push(field("申請メッセージ", note.clone(), false));
        }
        RichEmbed {
            title: Some(title.to_owned()),
            color: Some(color),
            fields,
            ..RichEmbed::default()
        }
    }
}

/// 利用申請のオーナー宛 DM の所在（決定後にその DM を編集してボタンを外すために控える）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DmMessageRef {
    pub channel_id: String,
    pub message_id: String,
}

/// 共有招待レコード（現行 `getShareById`）。
#[derive(Debug, Clone)]
pub struct ShareRecord {
    pub bot_id: BotId,
    pub shared_user_id: UserId,
    /// `"pending"` 等（現行 `share.status`）。
    pub status: String,
}

/// 公開ペルソナ（現行 `getPersonaById` かつ `is_public === 1`）。
#[derive(Debug, Clone)]
pub struct PersonaRecord {
    pub id: i64,
    pub name: String,
}

/// 利用申請・共有招待・ペルソナインポート（ボタンフロー）。
#[async_trait]
pub trait MembershipService: Send + Sync {
    /// メンバー外ユーザーの利用申請（現行 `submitMemberRequest`）。
    async fn submit_member_request(
        &self,
        bot_id: &BotId,
        guild_id: &str,
        applicant: &UserId,
        applicant_label: Option<String>,
        guild_label: Option<String>,
    ) -> SubmitOutcome;

    /// オーナーによる申請の承認/却下（現行 `decideMemberRequestById`）。
    async fn decide_member_request(
        &self,
        request_id: i64,
        decision: MemberDecision,
        actor: &UserId,
    ) -> DecisionOutcome;

    /// 申請に、送ったオーナー宛 DM の所在を控える（Web から決定したときの DM 編集用・best-effort）。
    async fn record_request_dm(&self, request_id: i64, dm: &DmMessageRef);

    /// 共有招待を引く（現行 `getShareById`）。
    async fn get_share(&self, share_id: i64) -> Option<ShareRecord>;

    /// 共有招待を承認（現行 `acceptShareInvite`）。
    async fn accept_share(&self, bot_id: &BotId, shared_user: &UserId);

    /// 共有招待を辞退・取消（現行 `revokeShare`）。
    async fn revoke_share(&self, bot_id: &BotId, shared_user: &UserId);

    /// 公開ペルソナをインポート（現行 `importPersona`）。成功なら true。
    ///
    /// # Errors
    /// 利用者ごとの件数の上限に達しているとき、利用者へそのまま見せる理由。
    async fn import_persona(&self, user_id: &UserId, persona_id: i64) -> Result<bool, String>;

    /// 公開ペルソナ（`is_public===1`）を引く（現行 `getPersonaById` フィルタ済み）。
    async fn get_public_persona(&self, persona_id: i64) -> Option<PersonaRecord>;
}

/// 利用申請の受付 DM 送信と、決定後のその DM の編集（Node `sendMemberRequestDM`）。
///
/// interaction ハンドラ（Discord ボタン経路）と Web の利用申請ルート（`yuuka-orchestrator::member_routes`）
/// が DB 確定後に呼ぶ。常に共有デフォルト Bot から送る（実装側で担保）。fire-and-forget
/// （失敗は握り潰す・DB 上の申請は Web 管理から拾えるため）。決定の結果は受付 DM の編集だけで示し、
/// 申請者へ別の DM は送らない。fake でユニットテスト可能にするため注入ポートにする
/// （[`DiscordMessenger`] が本実装）。
#[async_trait]
pub trait MemberDmSender: Send + Sync {
    /// 申請受付を Bot オーナーへ通知（承認/却下ボタン付き）。
    async fn send_request_dm(
        &self,
        owner_id: &str,
        bot_name: &str,
        applicant_label: &str,
        guild_label: &str,
        note: Option<&str>,
        request_id: i64,
    ) -> Option<DmMessageRef>;

    /// 受付 DM を決定済みの embed へ編集してボタンを外す（Web から決定した場合）。
    async fn close_request_dm(&self, dm: &DmMessageRef, request: &DecidedRequest) -> bool;
}

/// Bot 共有招待 DM の送信ポート（Node `sendShareInviteDM`）。
///
/// Web の共有招待ルート（`yuuka-orchestrator::share_routes`）が招待行の作成後に呼ぶ。常に共有デフォルト
/// Bot から `share_accept:{share_id}` / `share_decline:{share_id}` ボタン付きで送り、押下は
/// [`crate::interaction::decide`] が処理する（[`crate::DiscordMessenger`] が本実装）。送信失敗でも招待行は残る。
#[async_trait]
pub trait ShareInviteDm: Send + Sync {
    /// 招待先へ承認/辞退ボタン付き DM を送る（成功なら `true`）。
    async fn send_invite(
        &self,
        share_id: i64,
        target_user_id: &str,
        bot_name: &str,
        owner_name: &str,
        persona_name: Option<&str>,
    ) -> bool;
}

// ─── RateLimiter ─────────────────────────────────────────────────────────────

/// レート超過の種別（現行 `RateLimitResult.exceeded`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateExceeded {
    UserMinute,
    UserDay,
    GuildDay,
}

/// レート判定（現行 `RateLimitResult`）。
#[derive(Debug, Clone)]
pub struct RateDecision {
    pub allowed: bool,
    pub exceeded: Option<RateExceeded>,
}

impl RateDecision {
    /// 許可。
    #[must_use]
    pub fn allow() -> Self {
        Self {
            allowed: true,
            exceeded: None,
        }
    }

    /// 拒否（超過種別付き）。
    #[must_use]
    pub fn deny(exceeded: RateExceeded) -> Self {
        Self {
            allowed: false,
            exceeded: Some(exceeded),
        }
    }
}

/// 汎用モードのレート制限（現行 `consumeRateLimit`）。超過時は LLM を呼ばず定型応答。
#[async_trait]
pub trait RateLimiter: Send + Sync {
    /// 1 リクエストを消費して可否を返す（現行 `consumeRateLimit`）。
    async fn consume(&self, bot_id: &BotId, guild_id: &GuildId, user_id: &UserId) -> RateDecision;
}

/// レート超過時のユーザー向け定型文（現行 `rateLimitMessage` [`src/services/botRateLimit.ts:145-152`]・文言 1:1）。純関数。
#[must_use]
pub fn rate_limit_message(exceeded: RateExceeded) -> String {
    match exceeded {
        RateExceeded::UserMinute => {
            "⏳ 利用ペースが上限に達しました。1分ほど時間をおいてから再度お試しください。"
                .to_owned()
        }
        RateExceeded::UserDay => {
            "⏳ 本日のあなたの利用回数が上限に達しました。明日また利用できます。".to_owned()
        }
        RateExceeded::GuildDay => {
            "⏳ このサーバーの本日の利用回数が上限に達しました。明日また利用できます。".to_owned()
        }
    }
}
