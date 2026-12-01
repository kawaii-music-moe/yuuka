//! `/ws/chat` WebSocket transport（Node `src/server/chatWebSocket.ts` パリティ）。
//!
//! クライアントは **Rust デスクトップ**（`clients/desktop/src/model.rs` の `ClientFrame`/`ServerFrame`
//! が唯一の契約）。認証は **Bearer デスクトップトークン専用**（[`BearerUser`]・Cookie は受理しない＝
//! WS upgrade の CSWSH を構造的に封じる・B5）、`?botId=`（未指定は primary・システム Bot は不可）は
//! 接続時に 1 Bot へ束縛し [`has_bot_access`] で検証する。フレームは全て JSON テキスト。
//!
//! **実装範囲**: 接続時 `ready` → 受信 `msg` を [`TurnProcessor::process_secretary`] で処理し
//! `status`（thinking/writing）→ `done` を返す。`reset` はコンテキストクリア、`ping` は no-op。keepalive は
//! WS-native ping/pong（30 秒無応答でクローズ）。interaction は Discord と同じ判定処理を使い、
//! interim/push で途中応答・後続配信、update でボタンの消去と本文更新を行う。interim/push は
//! [`TurnDelivery`] 経由で送るため、エンジンが配信ハンドルを使うまで（R07）は `done` だけが流れる。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Router};
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use yuuka_core::BotId;
use yuuka_discord::interaction::{
    decide_component, parse_custom_id, ComponentInteractionDeps, InteractionPlan,
};
use yuuka_discord::{
    ActionRow, BotStatus, Button, ButtonStyle, FileAttachment, IncomingChat, InlineMedia,
    RichEmbed, StatusSink, TurnDelivery, TurnProcessor, TurnReply,
};
use yuuka_orchestrator::ChatEngine;
use yuuka_types::SessionUser;
use yuuka_web::{has_bot_access, AppState, BearerUser, Db};

/// keepalive ping 間隔（Node `PING_INTERVAL_MS = 30_000`）。
const PING_INTERVAL: Duration = Duration::from_secs(30);

/// 1 メッセージ添付上限（MB・config `DESKTOP_MAX_UPLOAD_MB`）。`Extension` 注入用 newtype。
#[derive(Debug, Clone, Copy)]
struct MaxUploadMb(u32);

/// `/ws/chat` ルータ（`ChatEngine` と添付上限を `Extension` で注入・`AppState` 上でマージ）。
/// `max_upload_mb` は config の `DESKTOP_MAX_UPLOAD_MB`（Node `config.desktopMaxUploadMb`・既定 20）。
pub fn ws_routes(engine: Arc<ChatEngine>, max_upload_mb: u32) -> Router<AppState> {
    ws_routes_configured(engine, max_upload_mb, None, false)
}

/// Discord と同じ業務ポート・通知経路を注入する本番用ルータ。
pub fn ws_routes_with_interactions(
    engine: Arc<ChatEngine>,
    max_upload_mb: u32,
    interactions: ComponentInteractionDeps,
    demo_components: bool,
) -> Router<AppState> {
    ws_routes_configured(engine, max_upload_mb, Some(interactions), demo_components)
}

#[derive(Clone)]
struct WsOptions {
    interactions: Option<ComponentInteractionDeps>,
    demo_components: bool,
}

fn ws_routes_configured(
    engine: Arc<ChatEngine>,
    max_upload_mb: u32,
    interactions: Option<ComponentInteractionDeps>,
    demo_components: bool,
) -> Router<AppState> {
    Router::new()
        .route("/ws/chat", get(ws_upgrade))
        .layer(Extension(engine))
        .layer(Extension(MaxUploadMb(max_upload_mb)))
        .layer(Extension(WsOptions {
            interactions,
            demo_components,
        }))
}

#[derive(Debug, Deserialize)]
struct BotQuery {
    #[serde(default, rename = "botId")]
    bot_id: Option<String>,
}

/// WS upgrade ハンドラ。**Bearer 専用**認証（[`BearerUser`]・CSWSH 対策 B5）→ botId アクセス検証 → upgrade。
async fn ws_upgrade(
    user: BearerUser,
    State(state): State<AppState>,
    Extension(engine): Extension<Arc<ChatEngine>>,
    Extension(max_upload): Extension<MaxUploadMb>,
    Extension(options): Extension<WsOptions>,
    Query(q): Query<BotQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    // 未指定は primary（自分の最初の Bot・無ければ共有された Bot）。システムデフォルト Bot は案内役で
    // タスクや予定を扱えないため、明示されても繋がない（issue #142）。
    let bot_id = match q.bot_id.filter(|s| !s.is_empty()) {
        Some(b) if b == BotId::SYSTEM_DEFAULT => {
            return (StatusCode::FORBIDDEN, "forbidden").into_response();
        }
        Some(b) => b,
        None => match list_bot_infos(&state.db, user.0.user_id.as_str())
            .await
            .into_iter()
            .next()
        {
            Some(b) => b.id,
            None => return (StatusCode::FORBIDDEN, "no bot").into_response(),
        },
    };
    match has_bot_access(&state.db, user.0.user_id.as_str(), &bot_id).await {
        Ok(true) => {}
        Ok(false) => return (StatusCode::FORBIDDEN, "forbidden").into_response(),
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "internal").into_response(),
    }
    ws.on_upgrade(move |socket| {
        handle_socket(
            socket,
            user.0,
            bot_id,
            state.db.clone(),
            engine,
            max_upload,
            options,
        )
    })
}

// ─── サーバ → クライアントのフレーム（clients/desktop/src/model.rs `ServerFrame` に一致） ───

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ServerFrame<'a> {
    Ready {
        user: &'a SessionUser,
        bot: BotInfo,
        bots: Vec<BotInfo>,
        #[serde(rename = "maxUploadMb")]
        max_upload_mb: u32,
    },
    Status {
        state: &'static str,
    },
    Done {
        #[serde(rename = "messageId")]
        message_id: String,
        text: String,
        embeds: Vec<serde_json::Value>,
        files: Vec<FilePayload>,
        components: Vec<serde_json::Value>,
        deferred: bool,
    },
    Interim {
        text: String,
    },
    Push {
        #[serde(rename = "messageId")]
        message_id: String,
        text: String,
        embeds: Vec<serde_json::Value>,
        files: Vec<FilePayload>,
        components: Vec<serde_json::Value>,
    },
    Update {
        #[serde(rename = "messageId")]
        message_id: String,
        text: String,
        components: Vec<serde_json::Value>,
    },
    Error {
        code: &'static str,
        message: String,
    },
}

#[derive(Serialize, Default)]
struct BotInfo {
    id: String,
    name: String,
    #[serde(rename = "discord_avatar_url", skip_serializing_if = "Option::is_none")]
    discord_avatar_url: Option<String>,
    primary: bool,
}

#[derive(Serialize)]
struct FilePayload {
    name: String,
    mime: String,
    data: String,
}

// ─── クライアント → サーバのフレーム（`ClientFrame`） ───

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ClientFrame {
    Msg {
        #[serde(default)]
        text: String,
        #[serde(default)]
        image: Option<WsAttachment>,
        #[serde(default)]
        audio: Option<WsAttachment>,
        #[serde(default)]
        attachments: Vec<WsAttachment>,
        #[serde(default, rename = "messageId")]
        message_id: Option<String>,
        #[serde(default, rename = "replyToId")]
        reply_to_id: Option<String>,
    },
    Reset,
    Ping,
    Interaction {
        #[serde(rename = "messageId")]
        message_id: String,
        #[serde(rename = "customId")]
        custom_id: String,
    },
    /// 未知の `type` は無視する（Node の `default: return`）。
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Deserialize)]
struct WsAttachment {
    mime: String,
    data: String,
}

/// 1 接続のライフサイクル。ready 配布 → フレーム処理 → keepalive。
async fn handle_socket(
    socket: WebSocket,
    user: SessionUser,
    bot_id: String,
    db: Db,
    engine: Arc<ChatEngine>,
    max_upload: MaxUploadMb,
    options: WsOptions,
) {
    let (mut sink, mut stream) = socket.split();
    // 送信は writer タスクへ集約（ステータスコールバックとメインループの並行送信を安全にする）。
    let (tx, mut rx) = mpsc::unbounded_channel::<Message>();
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if sink.send(m).await.is_err() {
                break;
            }
        }
    });

    // ready: 束縛 Bot・アクセス可能 Bot 一覧・添付上限を最初に配布する。
    let bots = list_bot_infos(&db, user.user_id.as_str()).await;
    let bound = bots
        .iter()
        .find(|b| b.id == bot_id)
        .map_or_else(|| synthetic_bot(&bot_id), clone_bot);
    let ready = ServerFrame::Ready {
        user: &user,
        bot: bound,
        bots,
        max_upload_mb: max_upload.0,
    };
    let _ = tx.send(json_msg(&ready));

    let output = Arc::new(WsOutput {
        tx: tx.clone(),
        buttons: Mutex::new(VecDeque::new()),
    });
    let interactions = options
        .interactions
        .unwrap_or_else(|| ComponentInteractionDeps {
            membership: Arc::new(yuuka_orchestrator::DbMembership::new(db.clone())),
            directory: Arc::new(yuuka_orchestrator::DbBotDirectory::new(db.clone(), None)),
            dm: Arc::new(yuuka_orchestrator::NullMemberDmSender),
        });
    let mut ticker = tokio::time::interval(PING_INTERVAL);
    ticker.tick().await; // 直近の即時 tick を消費。
    let mut is_alive = true;

    loop {
        tokio::select! {
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(Message::Text(t))) => {
                        handle_text(
                            t.as_str(),
                            &user,
                            &bot_id,
                            &engine,
                            &output,
                            max_upload,
                            &interactions,
                            options.demo_components,
                        )
                        .await;
                    }
                    Some(Ok(Message::Pong(_))) => is_alive = true,
                    Some(Ok(Message::Ping(p))) => {
                        let _ = tx.send(Message::Pong(p));
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {} // Binary 等は無視（プロトコルは JSON テキスト）。
                    Some(Err(_)) => break,
                }
            }
            _ = ticker.tick() => {
                // 前サイクルで pong が来ていなければ死活断定でクローズ。
                if !is_alive { break; }
                is_alive = false;
                if tx.send(Message::Ping(Vec::new().into())).is_err() { break; }
            }
        }
    }

    drop(tx);
    // deferred ターンが配信ハンドルを保持していても切断時に writer を残さない。
    writer.abort();
    let _ = writer.await;
}

/// テキストフレームを処理する（Node の受信スイッチ）。
#[allow(clippy::too_many_arguments)]
async fn handle_text(
    text: &str,
    user: &SessionUser,
    bot_id: &str,
    engine: &Arc<ChatEngine>,
    output: &Arc<WsOutput>,
    max_upload: MaxUploadMb,
    interactions: &ComponentInteractionDeps,
    demo_components: bool,
) {
    let tx = &output.tx;
    // 上限超過（base64 込みのフレーム長で概算）。Node は raw バイト長で判定する。
    if text.len() > (max_upload.0 as usize) * 1024 * 1024 {
        let _ = tx.send(json_msg(&err_frame(
            "too_large",
            format!(
                "メッセージが大きすぎます（上限 {}MB）。画像を縮小するか音声を短くしてください。",
                max_upload.0
            ),
        )));
        return;
    }
    let frame: ClientFrame = match serde_json::from_str(text) {
        Ok(f) => f,
        // JSON 不正 → internal（Node parity）。
        Err(_) => {
            let _ = tx.send(json_msg(&err_frame(
                "internal",
                "不正なメッセージ形式です。",
            )));
            return;
        }
    };

    match frame {
        ClientFrame::Msg {
            text,
            image,
            audio,
            attachments,
            message_id,
            reply_to_id,
        } => {
            if demo_components && text == "/__demo_buttons" {
                output.send_reply(
                    TurnReply {
                        text: "ボタンの動作確認".to_owned(),
                        components: vec![ActionRow {
                            buttons: vec![Button {
                                custom_id: format!("demo_echo:{}", random_message_id()),
                                label: "確認".to_owned(),
                                style: ButtonStyle::Primary,
                            }],
                        }],
                        ..TurnReply::default()
                    },
                    false,
                );
            } else {
                process_msg(
                    user,
                    bot_id,
                    engine,
                    output,
                    text,
                    image,
                    audio,
                    attachments,
                    message_id,
                    reply_to_id,
                )
                .await;
            }
        }
        ClientFrame::Reset => {
            if let Err(e) = engine.reset_context(user.user_id.as_str(), bot_id).await {
                tracing::warn!(error = %e, "ws reset のコンテキストクリアに失敗");
            }
        }
        ClientFrame::Interaction {
            message_id,
            custom_id,
        } => {
            process_interaction(
                user,
                output,
                interactions,
                message_id,
                custom_id,
                demo_components,
            )
            .await;
        }
        ClientFrame::Ping | ClientFrame::Unknown => {}
    }
}

/// `msg` フレームを 1 ターン処理して `done` を返す。
#[allow(clippy::too_many_arguments)]
async fn process_msg(
    user: &SessionUser,
    bot_id: &str,
    engine: &Arc<ChatEngine>,
    output: &Arc<WsOutput>,
    text: String,
    image: Option<WsAttachment>,
    audio: Option<WsAttachment>,
    attachments: Vec<WsAttachment>,
    message_id: Option<String>,
    reply_to_id: Option<String>,
) {
    let tx = &output.tx;
    // Gemini キー事前チェック（Node は processMessage 前に error/no_gemini_key を返す）。
    if !engine.user_has_gemini_key(user.user_id.as_str()).await {
        let _ = tx.send(json_msg(&err_frame(
            "no_gemini_key",
            "Gemini APIキーが未設定です。管理画面から設定してください。",
        )));
        return;
    }

    let incoming = match incoming_ws_chat(text, image, audio, attachments, message_id, reply_to_id)
    {
        Ok(incoming) => incoming,
        Err(message) => {
            let _ = tx.send(json_msg(&err_frame("invalid_attachment", message)));
            return;
        }
    };
    let status = status_sink(tx.clone());
    let bot = yuuka_core::BotId::new(bot_id.to_owned());
    let uid = yuuka_core::UserId::new(user.user_id.clone());

    let delivery = Arc::new(WsDelivery {
        output: output.clone(),
        state: Mutex::new(DeliveryState::default()),
    });
    match engine
        .process_secretary(&bot, &uid, incoming, status, delivery.clone())
        .await
    {
        Ok(reply) => {
            delivery.finish(reply);
        }
        Err(e) => {
            tracing::warn!(error = %e, "ws turn 処理に失敗");
            let _ = tx.send(json_msg(&err_frame(
                "internal",
                "処理中にエラーが発生しました。",
            )));
        }
    }
}

/// Build the save catalog only from this authenticated frame, never a reply reference.
fn incoming_ws_chat(
    text: String,
    image: Option<WsAttachment>,
    audio: Option<WsAttachment>,
    attachments: Vec<WsAttachment>,
    message_id: Option<String>,
    reply_to_id: Option<String>,
) -> Result<IncomingChat, &'static str> {
    if attachments.len() + usize::from(image.is_some()) + usize::from(audio.is_some()) > 10
        || message_id
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > 128)
    {
        return Err("添付またはmessageIdが不正です。");
    }
    let source_id = format!("ws:{}", message_id.unwrap_or_else(random_message_id));
    let mut timeline_attachments = Vec::new();
    for (position, a) in image
        .iter()
        .chain(audio.iter())
        .chain(attachments.iter())
        .enumerate()
    {
        if base64::engine::general_purpose::STANDARD
            .decode(&a.data)
            .ok()
            .is_none_or(|b| b.is_empty())
        {
            return Err("添付を読み込めませんでした。");
        }
        let mime = a
            .mime
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if mime.starts_with("image/") || mime.starts_with("video/") {
            timeline_attachments.push(yuuka_core::tool::ConversationAttachment {
                source_message_id: source_id.clone(),
                attachment_id: position.to_string(),
                position,
                mime_type: mime,
                data_base64: a.data.clone(),
            });
        }
    }
    Ok(IncomingChat {
        text,
        timeline_attachments,
        attachments: attachments.into_iter().map(to_media).collect(),
        image: image.map(to_media),
        audio: audio.map(to_media),
        reply_to_msg_id: reply_to_id,
        ..IncomingChat::default()
    })
}

/// ステータスコールバックを WS `status` フレームへ橋渡しする（`idle`・ツール実行中は送らない）。
fn status_sink(tx: mpsc::UnboundedSender<Message>) -> StatusSink {
    Arc::new(move |s: BotStatus| {
        let state = match s {
            BotStatus::Thinking => "thinking",
            BotStatus::Writing => "writing",
            // ツール実行中はフレームを送らない（直前の thinking/writing のまま・デスクトップ版は未対応）。
            BotStatus::Idle | BotStatus::CallingTool(_) => return,
        };
        let _ = tx.send(json_msg(&ServerFrame::Status { state }));
    })
}

/// [`TurnReply`] を `done` フレームへ写像する（files を base64 化・embeds は APIEmbed JSON へ・
/// components は Discord API JSON へ写像する）。
fn done_frame(reply: TurnReply) -> ServerFrame<'static> {
    let embeds = reply.embeds.iter().map(rich_embed_to_json).collect();
    let files = reply.files.into_iter().map(to_file_payload).collect();
    ServerFrame::Done {
        message_id: reply.message_id.unwrap_or_else(random_message_id),
        text: reply.text,
        embeds,
        files,
        components: components_to_json(&reply.components),
        deferred: reply.deferred,
    }
}

/// 接続内に実際に配信したボタンだけを受け付ける。履歴は最大128件。
struct WsOutput {
    tx: mpsc::UnboundedSender<Message>,
    buttons: Mutex<VecDeque<(String, Vec<String>)>>,
}

impl WsOutput {
    fn remember(&self, message_id: &str, rows: &[ActionRow]) {
        if rows.is_empty() {
            return;
        }
        let ids = rows
            .iter()
            .flat_map(|row| row.buttons.iter().map(|b| b.custom_id.clone()))
            .collect();
        let mut buttons = self.buttons.lock().unwrap_or_else(|p| p.into_inner());
        buttons.push_back((message_id.to_owned(), ids));
        while buttons.len() > 128 {
            buttons.pop_front();
        }
    }

    fn has_button(&self, message_id: &str, custom_id: &str) -> bool {
        self.buttons
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .any(|(id, buttons)| id == message_id && buttons.iter().any(|b| b == custom_id))
    }

    fn send_reply(&self, mut reply: TurnReply, push: bool) {
        let message_id = reply.message_id.clone().unwrap_or_else(random_message_id);
        self.remember(&message_id, &reply.components);
        reply.message_id = Some(message_id.clone());
        let frame = if push {
            ServerFrame::Push {
                message_id,
                text: reply.text,
                embeds: reply.embeds.iter().map(rich_embed_to_json).collect(),
                files: reply.files.into_iter().map(to_file_payload).collect(),
                components: components_to_json(&reply.components),
            }
        } else {
            done_frame(reply)
        };
        let _ = self.tx.send(json_msg(&frame));
    }

    fn update(&self, message_id: String, text: String) {
        self.buttons
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .retain(|(id, _)| id != &message_id);
        let _ = self.tx.send(json_msg(&ServerFrame::Update {
            message_id,
            text,
            components: vec![],
        }));
    }
}

#[derive(Default)]
struct DeliveryState {
    done_sent: bool,
    pending: Vec<TurnReply>,
}

/// 即時完了したバックグラウンド処理でも、done → push の順序を保証する。
struct WsDelivery {
    output: Arc<WsOutput>,
    state: Mutex<DeliveryState>,
}

impl WsDelivery {
    fn finish(&self, reply: TurnReply) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        self.output.send_reply(reply, false);
        state.done_sent = true;
        for reply in state.pending.drain(..) {
            self.output.send_reply(reply, true);
        }
    }
}

#[async_trait]
impl TurnDelivery for WsDelivery {
    async fn on_interim(&self, text: String) {
        let _ = self
            .output
            .tx
            .send(json_msg(&ServerFrame::Interim { text }));
    }

    async fn deliver_final(&self, reply: TurnReply) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.done_sent {
            self.output.send_reply(reply, true);
        } else {
            state.pending.push(reply);
        }
    }
}

async fn process_interaction(
    user: &SessionUser,
    output: &WsOutput,
    deps: &ComponentInteractionDeps,
    message_id: String,
    custom_id: String,
    demo_components: bool,
) {
    if !output.has_button(&message_id, &custom_id) {
        let _ = output.tx.send(json_msg(&err_frame(
            "internal",
            "このボタンは無効か、既に処理済みです。",
        )));
        return;
    }
    let (action, id, extra) = parse_custom_id(&custom_id);
    let plan = if action == "demo_echo" && demo_components {
        InteractionPlan::Update {
            content: format!("ボタンを受け取りました: {id}"),
            embeds: Vec::new(),
            followup: None,
        }
    } else {
        decide_component(
            deps,
            action,
            id,
            extra,
            &yuuka_core::UserId::new(user.user_id.clone()),
            Some(user.username.clone()),
            None,
        )
        .await
    };
    apply_interaction_plan(output, message_id, plan);
}

fn apply_interaction_plan(output: &WsOutput, message_id: String, plan: InteractionPlan) {
    match plan {
        InteractionPlan::Reply(text) => output.send_reply(TurnReply::text(text), true),
        InteractionPlan::Update {
            content,
            embeds,
            followup,
        } => {
            // update フレームは本文だけを運ぶ。埋め込みだけの更新（決定済みの利用申請）は見出しを本文にする。
            let text = match embeds.first().and_then(|e| e.title.clone()) {
                Some(title) if content.is_empty() => title,
                _ => content,
            };
            output.update(message_id, text);
            if let Some(followup) = followup {
                output.send_reply(
                    TurnReply {
                        text: followup.content,
                        components: followup.components,
                        ..TurnReply::default()
                    },
                    true,
                );
            }
        }
        InteractionPlan::Ignore => {}
    }
}

fn components_to_json(rows: &[ActionRow]) -> Vec<serde_json::Value> {
    rows.iter()
        .map(|row| {
            let buttons: Vec<_> = row
                .buttons
                .iter()
                .map(|button| {
                    let style = match button.style {
                        ButtonStyle::Primary => 1,
                        ButtonStyle::Secondary => 2,
                        ButtonStyle::Success => 3,
                        ButtonStyle::Danger => 4,
                    };
                    serde_json::json!({
                        "type": 2,
                        "style": style,
                        "label": button.label,
                        "custom_id": button.custom_id,
                    })
                })
                .collect();
            serde_json::json!({ "type": 1, "components": buttons })
        })
        .collect()
}

/// provider 中立 [`RichEmbed`] を discord.js `EmbedBuilder.toJSON()`（APIEmbed）形の JSON へ写像する。
/// desktop クライアント（`clients/desktop/src/model.rs` の `Embed`）が `title/description/color/
/// fields/footer` を読む。`color` は 10 進 RGB 整数（serde が u32 を数値直列化）。
fn rich_embed_to_json(e: &RichEmbed) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    if let Some(title) = &e.title {
        obj.insert("title".to_owned(), serde_json::Value::String(title.clone()));
    }
    if let Some(desc) = &e.description {
        obj.insert(
            "description".to_owned(),
            serde_json::Value::String(desc.clone()),
        );
    }
    if let Some(color) = e.color {
        obj.insert("color".to_owned(), serde_json::json!(color));
    }
    if !e.fields.is_empty() {
        let fields: Vec<serde_json::Value> = e
            .fields
            .iter()
            .map(|f| serde_json::json!({ "name": f.name, "value": f.value, "inline": f.inline }))
            .collect();
        obj.insert("fields".to_owned(), serde_json::Value::Array(fields));
    }
    if let Some(footer) = &e.footer {
        obj.insert("footer".to_owned(), serde_json::json!({ "text": footer }));
    }
    serde_json::Value::Object(obj)
}

fn err_frame(code: &'static str, message: impl Into<String>) -> ServerFrame<'static> {
    ServerFrame::Error {
        code,
        message: message.into(),
    }
}

fn to_media(a: WsAttachment) -> InlineMedia {
    InlineMedia {
        data_base64: a.data,
        mime_type: a.mime,
    }
}

fn to_file_payload(f: FileAttachment) -> FilePayload {
    let mime = if f.name.ends_with(".png") {
        "image/png"
    } else if f.name.ends_with(".jpg") || f.name.ends_with(".jpeg") {
        "image/jpeg"
    } else {
        "application/octet-stream"
    };
    FilePayload {
        name: f.name,
        mime: mime.to_owned(),
        data: base64::engine::general_purpose::STANDARD.encode(f.bytes),
    }
}

/// フレームを JSON テキストの WS メッセージへ（直列化失敗は空メッセージに倒す・実質発生しない）。
fn json_msg<T: Serialize>(frame: &T) -> Message {
    match serde_json::to_string(frame) {
        Ok(s) => Message::Text(s.into()),
        Err(_) => Message::Text(String::new().into()),
    }
}

/// `messageId`（16 バイト CSPRNG hex・Node `randomUUID` の代替）。
fn random_message_id() -> String {
    let mut b = [0u8; 16];
    if getrandom::getrandom(&mut b).is_err() {
        return "0".repeat(32);
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// アクセス可能 Bot 一覧を [`BotInfo`] で返す（Node `listBotsForUser().map(toBotInfo)`）。
///
/// `/api/bots` と同じく、システムデフォルト Bot は持ち主（管理者）でも含めない。並びは自分の Bot →
/// 共有された Bot（それぞれ作成順）で、先頭を `primary` にする（デスクトップの初回接続先）。
async fn list_bot_infos(db: &Db, user_id: &str) -> Vec<BotInfo> {
    let user_id = user_id.to_owned();
    let rows = db
        .read
        .read(move |conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT DISTINCT b.id, b.name, b.discord_avatar_url FROM bots b \
                     LEFT JOIN bot_shares s ON s.bot_id = b.id AND s.shared_user_id = ?1 AND s.status = 'active' \
                     WHERE (b.user_id = ?1 OR s.id IS NOT NULL) AND b.id != 'system_default' \
                     ORDER BY (b.user_id = ?1) DESC, b.created_at ASC",
                )
                .map_err(yuuka_db::map_sqlite)?;
            let out = stmt
                .query_map([user_id], |r| {
                    Ok(BotInfo {
                        id: r.get::<_, String>(0)?,
                        name: r.get::<_, String>(1)?,
                        discord_avatar_url: r.get::<_, Option<String>>(2)?,
                        primary: false, // 下で先頭に設定。
                    })
                })
                .map_err(yuuka_db::map_sqlite)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(yuuka_db::map_sqlite)?;
            Ok(out)
        })
        .await
        .unwrap_or_default();
    let mut rows = rows;
    if let Some(first) = rows.first_mut() {
        first.primary = true;
    }
    rows
}

/// 一覧に無い束縛 Bot の合成情報（Node の `?? { id, name: botId, ... }`）。
fn synthetic_bot(bot_id: &str) -> BotInfo {
    BotInfo {
        id: bot_id.to_owned(),
        name: bot_id.to_owned(),
        discord_avatar_url: None,
        primary: false,
    }
}

fn clone_bot(b: &BotInfo) -> BotInfo {
    BotInfo {
        id: b.id.clone(),
        name: b.name.clone(),
        discord_avatar_url: b.discord_avatar_url.clone(),
        primary: b.primary,
    }
}

#[cfg(test)]
mod tests {
    use super::{err_frame, incoming_ws_chat, BotInfo, ServerFrame, WsAttachment};
    use yuuka_types::{Role, SessionUser};

    #[test]
    fn ready_frame_shape_matches_desktop_contract() {
        let user = SessionUser {
            user_id: "u1".to_owned(),
            username: "yuu".to_owned(),
            role: Role::User,
        };
        let ready = ServerFrame::Ready {
            user: &user,
            bot: BotInfo {
                id: "system_default".to_owned(),
                name: "デフォルト".to_owned(),
                discord_avatar_url: None,
                primary: true,
            },
            bots: vec![],
            max_upload_mb: 20,
        };
        let v: serde_json::Value = serde_json::to_value(&ready).expect("ser");
        assert_eq!(v["type"], "ready");
        assert_eq!(v["user"]["discordId"], "u1");
        assert_eq!(v["bot"]["id"], "system_default");
        assert_eq!(v["bot"]["primary"], true);
        // discord_avatar_url は None なので出力されない。
        assert!(v["bot"].get("discord_avatar_url").is_none());
        assert_eq!(v["maxUploadMb"], 20);
    }

    #[test]
    fn status_and_error_and_done_shapes() {
        let s: serde_json::Value =
            serde_json::to_value(ServerFrame::Status { state: "thinking" }).unwrap();
        assert_eq!(s["type"], "status");
        assert_eq!(s["state"], "thinking");

        let e: serde_json::Value = serde_json::to_value(err_frame("no_gemini_key", "x")).unwrap();
        assert_eq!(e["type"], "error");
        assert_eq!(e["code"], "no_gemini_key");

        let d: serde_json::Value = serde_json::to_value(ServerFrame::Done {
            message_id: "m1".to_owned(),
            text: "はい。".to_owned(),
            embeds: vec![],
            files: vec![],
            components: vec![],
            deferred: false,
        })
        .unwrap();
        assert_eq!(d["type"], "done");
        assert_eq!(d["messageId"], "m1");
        assert_eq!(d["deferred"], false);
        assert!(d["files"].is_array());
    }

    #[test]
    fn rich_embed_to_json_matches_apiembed_shape() {
        use yuuka_discord::{EmbedField, RichEmbed};
        let full = RichEmbed {
            title: Some("天気".to_owned()),
            description: Some("晴れ".to_owned()),
            color: Some(0x00b0f4),
            fields: vec![EmbedField {
                name: "最高".to_owned(),
                value: "30".to_owned(),
                inline: true,
            }],
            footer: Some("気象庁".to_owned()),
        };
        let v = super::rich_embed_to_json(&full);
        assert_eq!(v["title"], "天気");
        assert_eq!(v["description"], "晴れ");
        assert_eq!(v["color"].as_u64(), Some(0x00b0f4)); // 10 進 RGB 整数。
        assert_eq!(v["fields"][0]["name"], "最高");
        assert_eq!(v["fields"][0]["inline"], true);
        assert_eq!(v["footer"]["text"], "気象庁");

        // 省略フィールドはキー自体を出さない（discord.js APIEmbed 準拠）。
        let minimal = RichEmbed {
            title: Some("t".to_owned()),
            description: None,
            color: None,
            fields: vec![],
            footer: None,
        };
        let v = super::rich_embed_to_json(&minimal);
        assert_eq!(v["title"], "t");
        assert!(v.get("description").is_none());
        assert!(v.get("color").is_none());
        assert!(v.get("fields").is_none());
        assert!(v.get("footer").is_none());
    }

    #[test]
    fn client_frame_parses_msg_reset_ping_and_unknown() {
        use super::ClientFrame;
        assert!(matches!(
            serde_json::from_str::<ClientFrame>(r#"{"type":"msg","text":"hi"}"#).unwrap(),
            ClientFrame::Msg { .. }
        ));
        assert!(matches!(
            serde_json::from_str::<ClientFrame>(r#"{"type":"reset"}"#).unwrap(),
            ClientFrame::Reset
        ));
        assert!(matches!(
            serde_json::from_str::<ClientFrame>(r#"{"type":"ping"}"#).unwrap(),
            ClientFrame::Ping
        ));
        // 未知 type は Unknown（落ちない）。
        assert!(matches!(
            serde_json::from_str::<ClientFrame>(r#"{"type":"whatever"}"#).unwrap(),
            ClientFrame::Unknown
        ));
        // replyToId / 添付キーの検証。
        let f = serde_json::from_str::<ClientFrame>(
            r#"{"type":"msg","text":"x","image":{"mime":"image/png","data":"QUJD"},"replyToId":"9"}"#,
        )
        .unwrap();
        assert!(matches!(&f, ClientFrame::Msg { .. }));
        if let ClientFrame::Msg {
            image, reply_to_id, ..
        } = f
        {
            assert_eq!(image.unwrap().mime, "image/png");
            assert_eq!(reply_to_id.as_deref(), Some("9"));
        }
    }

    #[test]
    fn ordered_current_media_catalog_and_stable_frame_identity() {
        let att = |mime: &str| WsAttachment {
            mime: mime.to_owned(),
            data: "AQID".to_owned(),
        };
        let first = incoming_ws_chat(
            "save".to_owned(),
            Some(att("image/png")),
            Some(att("audio/ogg")),
            vec![att("video/mp4")],
            Some("frame-42".to_owned()),
            Some("someone-elses-message".to_owned()),
        )
        .unwrap();
        assert_eq!(
            first
                .timeline_attachments
                .iter()
                .map(|a| a.position)
                .collect::<Vec<_>>(),
            vec![0, 2]
        );
        assert!(first
            .timeline_attachments
            .iter()
            .all(|a| a.source_message_id == "ws:frame-42"));
        assert_eq!(first.timeline_attachments[1].mime_type, "video/mp4");
        let replay = incoming_ws_chat(
            "save".to_owned(),
            Some(att("image/png")),
            None,
            Vec::new(),
            Some("frame-42".to_owned()),
            None,
        )
        .unwrap();
        assert_eq!(
            replay.timeline_attachments[0].source_message_id,
            first.timeline_attachments[0].source_message_id
        );
        let reference_only = incoming_ws_chat(
            "save".to_owned(),
            None,
            None,
            Vec::new(),
            None,
            Some("old".to_owned()),
        )
        .unwrap();
        assert!(reference_only.timeline_attachments.is_empty());
        assert!(incoming_ws_chat(
            String::new(),
            Some(WsAttachment {
                mime: "image/png".to_owned(),
                data: "invalid".to_owned()
            }),
            None,
            Vec::new(),
            None,
            None
        )
        .is_err());
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]
mod interaction_tests {
    use super::*;

    fn output() -> (Arc<WsOutput>, mpsc::UnboundedReceiver<Message>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Arc::new(WsOutput {
                tx,
                buttons: Mutex::new(VecDeque::new()),
            }),
            rx,
        )
    }

    fn next(rx: &mut mpsc::UnboundedReceiver<Message>) -> serde_json::Value {
        let Message::Text(text) = rx.try_recv().unwrap() else {
            return serde_json::Value::Null;
        };
        serde_json::from_str(text.as_str()).unwrap()
    }

    fn rows() -> Vec<ActionRow> {
        vec![ActionRow {
            buttons: vec![Button {
                custom_id: "demo_echo:nonce".to_owned(),
                label: "確認".to_owned(),
                style: ButtonStyle::Primary,
            }],
        }]
    }

    #[test]
    fn component_reply_and_update_use_desktop_wire_contract() {
        let (output, mut rx) = output();
        output.send_reply(
            TurnReply {
                message_id: Some("log:42".to_owned()),
                components: rows(),
                ..TurnReply::text("確認してください")
            },
            false,
        );
        let done = next(&mut rx);
        assert_eq!(done["messageId"], "log:42");
        assert_eq!(done["components"][0]["type"], 1);
        assert_eq!(
            done["components"][0]["components"][0]["custom_id"],
            "demo_echo:nonce"
        );
        assert!(output.has_button("log:42", "demo_echo:nonce"));
        assert!(!output.has_button("other", "demo_echo:nonce"));
        assert!(!output.has_button("log:42", "persona_import:999"));
        apply_interaction_plan(
            &output,
            "log:42".to_owned(),
            InteractionPlan::Update {
                content: "完了".to_owned(),
                embeds: Vec::new(),
                followup: Some(yuuka_discord::interaction::Followup {
                    content: "次の確認".to_owned(),
                    components: rows(),
                }),
            },
        );
        let update = next(&mut rx);
        assert_eq!(update["type"], "update");
        assert_eq!(update["messageId"], "log:42");
        assert_eq!(update["components"], serde_json::json!([]));
        assert!(!output.has_button("log:42", "demo_echo:nonce"));
        let push = next(&mut rx);
        assert_eq!(push["type"], "push");
        assert!(output.has_button(push["messageId"].as_str().unwrap(), "demo_echo:nonce"));
    }

    #[tokio::test]
    async fn final_delivery_waits_for_deferred_done_and_preserves_components() {
        let (output, mut rx) = output();
        let delivery = WsDelivery {
            output,
            state: Mutex::new(DeliveryState::default()),
        };
        delivery.on_interim("処理中".to_owned()).await;
        assert_eq!(next(&mut rx)["type"], "interim");
        delivery
            .deliver_final(TurnReply {
                components: rows(),
                ..TurnReply::text("完了")
            })
            .await;
        assert!(rx.try_recv().is_err());
        delivery.finish(TurnReply {
            deferred: true,
            ..TurnReply::default()
        });
        let done = next(&mut rx);
        assert_eq!(done["type"], "done");
        assert_eq!(done["deferred"], true);
        let push = next(&mut rx);
        assert_eq!(push["type"], "push");
        assert_eq!(push["text"], "完了");
        assert_eq!(push["components"][0]["components"][0]["style"], 1);
    }

    #[test]
    fn interaction_requires_message_and_custom_ids() {
        assert!(serde_json::from_str::<ClientFrame>(r#"{"type":"interaction"}"#).is_err());
        let frame = serde_json::from_str::<ClientFrame>(
            r#"{"type":"interaction","messageId":"m","customId":"demo_echo:n"}"#,
        )
        .unwrap();
        assert!(matches!(
            frame,
            ClientFrame::Interaction { message_id, custom_id }
                if message_id == "m" && custom_id == "demo_echo:n"
        ));
    }
}
