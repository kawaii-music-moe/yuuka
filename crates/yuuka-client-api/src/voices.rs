//! Bot の読み上げの声（Irodori-TTS の話者条件）。
//!
//! 声は利用者ではなく Bot のもの（V47 で利用者ごとの `client_voices` から移した）。管理画面の Bot の「声」
//! ページで、その Bot を管理できる人（作成者・管理者。他の Bot 設定と同じ `requireOwnedBot`）が作成・試聴・
//! 選択・削除する（`/api/bots/voices*?botId=`）。PWA・Android はその Bot と話すときに選択中の声で読み上げる
//! （`/api/client/voice*?botId=`・`resolve_scope` で Bot を使える人＝作成者と共有相手なら読める）。
//!
//! 声のサンプルの音声そのものは受け取らない。話者エンコーダに通した結果（話者条件）だけを受け取り、BLOB として
//! 保存する。一覧は軽い形（本体なし）で返し、本体は `.../state` で生のバイト列として配る（端末はキャッシュする）。

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::Engine as _;
use rusqlite::{params, OptionalExtension, Row};
use serde::Deserialize;
use yuuka_db::map_sqlite;
use yuuka_orchestrator::bot_repo;
use yuuka_web::{AppState, AuthenticatedUser, Db};

use crate::dto::{VoiceCreateInput, VoicePatch, VoiceView};
use crate::error::ClientApiError;

/// 話者条件の 1 トークンの次元（Irodori-TTS v4.1 の speaker_dim）。
pub const SPEAKER_DIM: usize = 768;
/// 1 つの声のトークン数の上限（120 秒のサンプルで約 750）。
pub const MAX_TOKENS: usize = 1024;
/// 1 つの Bot に保存できる声の数。
pub const MAX_VOICES_PER_BOT: i64 = 30;
pub const NAME_MAX_CHARS: usize = 40;
pub const CAPTION_MAX_CHARS: usize = 200;
const SPEAKER_MODEL_MAX_CHARS: usize = 64;

pub fn routes() -> Router<AppState> {
    Router::new()
        // 管理画面（Bot を管理できる人だけ）
        .route("/api/bots/voices", get(list).post(create))
        .route(
            "/api/bots/voices/{id}",
            axum::routing::patch(update).delete(remove),
        )
        .route("/api/bots/voices/{id}/state", get(state))
        // PWA・Android（Bot を使える人）
        .route("/api/client/voice", get(active))
        .route("/api/client/voice/state", get(active_state))
}

#[derive(Debug, Default, Deserialize)]
struct BotQuery {
    #[serde(default, rename = "botId")]
    bot_id: Option<String>,
}

const COLUMNS: &str = "id, name, caption, source, seconds, speaker_model, tokens, speaker_mask, \
     active, created_at, updated_at";

fn view(r: &Row<'_>) -> rusqlite::Result<VoiceView> {
    let mask: String = r.get(7)?;
    Ok(VoiceView {
        id: r.get::<_, i64>(0)?.to_string(),
        name: r.get(1)?,
        caption: r.get(2)?,
        source: r.get(3)?,
        seconds: r.get(4)?,
        speaker_model: r.get(5)?,
        tokens: r.get(6)?,
        // 書き込み時に検証済みの JSON。壊れていたら全トークン有効として扱う（話者条件は使える）。
        mask: serde_json::from_str(&mask).unwrap_or_default(),
        active: r.get::<_, i64>(8)? != 0,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
    })
}

fn parse_id(raw: &str) -> Result<i64, ClientApiError> {
    raw.parse::<i64>()
        .map_err(|_| ClientApiError::not_found("voice not found"))
}

fn trimmed(value: &str, max: usize, field: &str) -> Result<String, ClientApiError> {
    let value = value.trim();
    if value.chars().count() > max {
        return Err(ClientApiError::bad_request(format!(
            "{field} は {max} 文字以内にしてください"
        )));
    }
    Ok(value.to_owned())
}

/// `?botId=` の Bot を管理できるか確かめる（他の Bot 設定の `requireOwnedBot` と同じ: 未指定は 400・
/// 未知の Bot は 404・作成者でも管理者でもなければ 403）。成功すれば Bot の id を返す。
async fn owned_bot(
    db: &Db,
    user: &AuthenticatedUser,
    query: &BotQuery,
) -> Result<String, ClientApiError> {
    let bot_id = query.bot_id.as_deref().map(str::trim).unwrap_or_default();
    if bot_id.is_empty() {
        return Err(ClientApiError::bad_request("botId が必要です。"));
    }
    let bot = bot_repo::get_bot(db, bot_id)
        .await?
        .ok_or_else(|| ClientApiError::not_found("Botが見つかりません。"))?;
    let uid = user.0.user_id.as_str();
    if bot.owner_id != uid && !bot_repo::is_admin(db, uid).await? {
        return Err(ClientApiError::forbidden(
            "Botの作成者のみが設定を変更できます。",
        ));
    }
    Ok(bot.id)
}

/// 作成リクエストを検証し、保存する値（話者条件のバイト列を含む）にする。
fn validate(input: VoiceCreateInput) -> Result<NewVoice, ClientApiError> {
    let name = trimmed(&input.name, NAME_MAX_CHARS, "名前")?;
    if name.is_empty() {
        return Err(ClientApiError::bad_request("名前を入力してください"));
    }
    let caption = trimmed(&input.caption, CAPTION_MAX_CHARS, "話し方の指定")?;
    if !matches!(input.source.as_str(), "sample" | "design") {
        return Err(ClientApiError::bad_request("source が不正です"));
    }
    if !input.seconds.is_finite() || !(0.0..=600.0).contains(&input.seconds) {
        return Err(ClientApiError::bad_request("seconds が不正です"));
    }
    let speaker_model = input.speaker_model.trim().to_owned();
    if speaker_model.is_empty() || speaker_model.chars().count() > SPEAKER_MODEL_MAX_CHARS {
        return Err(ClientApiError::bad_request("speakerModel が不正です"));
    }
    let tokens = input.mask.len();
    if tokens == 0 || tokens > MAX_TOKENS {
        return Err(ClientApiError::bad_request("声のデータが長すぎるか空です"));
    }
    let state = base64::engine::general_purpose::STANDARD
        .decode(input.state_base64.as_bytes())
        .map_err(|_| ClientApiError::bad_request("stateBase64 が不正です"))?;
    if state.len() != tokens * SPEAKER_DIM * 4 {
        return Err(ClientApiError::bad_request(
            "声のデータの大きさが mask と合いません",
        ));
    }
    let mask = serde_json::to_string(&input.mask).map_err(ClientApiError::internal)?;
    Ok(NewVoice {
        name,
        caption,
        source: input.source,
        seconds: input.seconds,
        speaker_model,
        tokens: i64::try_from(tokens).map_err(ClientApiError::internal)?,
        state,
        mask,
        active: input.active,
    })
}

struct NewVoice {
    name: String,
    caption: String,
    source: String,
    seconds: f64,
    speaker_model: String,
    tokens: i64,
    state: Vec<u8>,
    mask: String,
    active: bool,
}

enum Inserted {
    Voice(Box<VoiceView>),
    TooMany,
}

fn select_one(conn: &rusqlite::Connection, id: i64) -> Result<VoiceView, yuuka_core::DbError> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM bot_voices WHERE id = ?1"),
        params![id],
        view,
    )
    .map_err(map_sqlite)
}

/// `GET /api/bots/voices?botId=` — その Bot の声の一覧（作成順・本体なし）。
async fn list(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(query): Query<BotQuery>,
) -> Result<Json<Vec<VoiceView>>, ClientApiError> {
    let bot_id = owned_bot(&db, &user, &query).await?;
    let voices = db
        .read
        .read(move |conn| {
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT {COLUMNS} FROM bot_voices WHERE bot_id = ?1 ORDER BY id"
                ))
                .map_err(map_sqlite)?;
            let rows = stmt.query_map(params![bot_id], view).map_err(map_sqlite)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(map_sqlite)
        })
        .await?;
    Ok(Json(voices))
}

/// `POST /api/bots/voices?botId=` — 声を保存する（`active: true` なら同時に読み上げに使う声にする）。
async fn create(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(query): Query<BotQuery>,
    Json(input): Json<VoiceCreateInput>,
) -> Result<Response, ClientApiError> {
    let bot_id = owned_bot(&db, &user, &query).await?;
    let voice = validate(input)?;
    let uid = user.0.user_id.clone();
    let inserted = db
        .writer
        .transaction(move |tx| {
            let count: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM bot_voices WHERE bot_id = ?1",
                    params![bot_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite)?;
            if count >= MAX_VOICES_PER_BOT {
                return Ok(Inserted::TooMany);
            }
            if voice.active {
                tx.execute(
                    "UPDATE bot_voices SET active = 0 WHERE bot_id = ?1 AND active = 1",
                    params![bot_id],
                )
                .map_err(map_sqlite)?;
            }
            tx.execute(
                "INSERT INTO bot_voices \
                   (bot_id, name, caption, source, seconds, speaker_model, tokens, speaker_state, \
                    speaker_mask, active, created_by) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    bot_id,
                    voice.name,
                    voice.caption,
                    voice.source,
                    voice.seconds,
                    voice.speaker_model,
                    voice.tokens,
                    voice.state,
                    voice.mask,
                    i64::from(voice.active),
                    uid
                ],
            )
            .map_err(map_sqlite)?;
            let id = tx.last_insert_rowid();
            select_one(tx, id).map(|v| Inserted::Voice(Box::new(v)))
        })
        .await?;
    match inserted {
        Inserted::Voice(v) => Ok((StatusCode::CREATED, Json(*v)).into_response()),
        Inserted::TooMany => Err(ClientApiError::conflict(format!(
            "1 つの Bot に保存できる声は {MAX_VOICES_PER_BOT} 個までです。使わない声を削除してください"
        ))),
    }
}

/// `PATCH /api/bots/voices/{id}?botId=` — 名前・話し方を変える。`active: true` で読み上げに使う声にし
/// （他の声の選択は外れる）、`active: false` で選択を外す（既定の声で読む）。
async fn update(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(query): Query<BotQuery>,
    Path(id): Path<String>,
    Json(patch): Json<VoicePatch>,
) -> Result<Json<VoiceView>, ClientApiError> {
    let bot_id = owned_bot(&db, &user, &query).await?;
    let id = parse_id(&id)?;
    let name = patch
        .name
        .as_deref()
        .map(|n| trimmed(n, NAME_MAX_CHARS, "名前"))
        .transpose()?;
    if name.as_deref().is_some_and(str::is_empty) {
        return Err(ClientApiError::bad_request("名前を入力してください"));
    }
    let caption = patch
        .caption
        .as_deref()
        .map(|c| trimmed(c, CAPTION_MAX_CHARS, "話し方の指定"))
        .transpose()?;
    let active = patch.active;
    let updated = db
        .writer
        .transaction(move |tx| {
            let exists = tx
                .query_row(
                    "SELECT 1 FROM bot_voices WHERE id = ?1 AND bot_id = ?2",
                    params![id, bot_id],
                    |_| Ok(()),
                )
                .optional()
                .map_err(map_sqlite)?
                .is_some();
            if !exists {
                return Ok(None);
            }
            if active == Some(true) {
                tx.execute(
                    "UPDATE bot_voices SET active = 0 WHERE bot_id = ?1 AND active = 1 AND id <> ?2",
                    params![bot_id, id],
                )
                .map_err(map_sqlite)?;
            }
            tx.execute(
                "UPDATE bot_voices SET name = COALESCE(?2, name), caption = COALESCE(?3, caption), \
                   active = COALESCE(?4, active), updated_at = datetime('now', 'localtime') \
                 WHERE id = ?1",
                params![id, name, caption, active.map(i64::from)],
            )
            .map_err(map_sqlite)?;
            select_one(tx, id).map(Some)
        })
        .await?;
    updated
        .map(Json)
        .ok_or_else(|| ClientApiError::not_found("voice not found"))
}

/// `DELETE /api/bots/voices/{id}?botId=`（選択中の声を消したら、その Bot は既定の声で読む）。
async fn remove(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(query): Query<BotQuery>,
    Path(id): Path<String>,
) -> Result<StatusCode, ClientApiError> {
    let bot_id = owned_bot(&db, &user, &query).await?;
    let id = parse_id(&id)?;
    let deleted = db
        .writer
        .execute(move |conn| {
            conn.execute(
                "DELETE FROM bot_voices WHERE id = ?1 AND bot_id = ?2",
                params![id, bot_id],
            )
            .map_err(map_sqlite)
        })
        .await?;
    if deleted == 0 {
        return Err(ClientApiError::not_found("voice not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/bots/voices/{id}/state?botId=` — 話者条件の本体（管理画面の試聴用）。
async fn state(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(query): Query<BotQuery>,
    Path(id): Path<String>,
) -> Result<Response, ClientApiError> {
    let bot_id = owned_bot(&db, &user, &query).await?;
    let id = parse_id(&id)?;
    let bytes: Option<Vec<u8>> = db
        .read
        .read(move |conn| {
            conn.query_row(
                "SELECT speaker_state FROM bot_voices WHERE id = ?1 AND bot_id = ?2",
                params![id, bot_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sqlite)
        })
        .await?;
    state_response(bytes)
}

/// `GET /api/client/voice?botId=` — その Bot の読み上げに使う声（選ばれていなければ `null`）。
async fn active(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(query): Query<BotQuery>,
) -> Result<Json<Option<VoiceView>>, ClientApiError> {
    let scope = crate::routes::client_scope(&db, &user, query.bot_id.as_deref()).await?;
    let bot_id = scope.bot_id().as_str().to_owned();
    let voice = db
        .read
        .read(move |conn| {
            conn.query_row(
                &format!("SELECT {COLUMNS} FROM bot_voices WHERE bot_id = ?1 AND active = 1"),
                params![bot_id],
                view,
            )
            .optional()
            .map_err(map_sqlite)
        })
        .await?;
    Ok(Json(voice))
}

/// `GET /api/client/voice/state?botId=` — 読み上げに使う声の話者条件（選ばれていなければ 404）。
async fn active_state(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(query): Query<BotQuery>,
) -> Result<Response, ClientApiError> {
    let scope = crate::routes::client_scope(&db, &user, query.bot_id.as_deref()).await?;
    let bot_id = scope.bot_id().as_str().to_owned();
    let bytes: Option<Vec<u8>> = db
        .read
        .read(move |conn| {
            conn.query_row(
                "SELECT speaker_state FROM bot_voices WHERE bot_id = ?1 AND active = 1",
                params![bot_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sqlite)
        })
        .await?;
    state_response(bytes)
}

fn state_response(bytes: Option<Vec<u8>>) -> Result<Response, ClientApiError> {
    let bytes = bytes.ok_or_else(|| ClientApiError::not_found("voice not found"))?;
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        // ログインした人だけが読むデータなので共有キャッシュには載せない（端末側でキャッシュする）。
        .header(header::CACHE_CONTROL, "private, no-store")
        .body(Body::from(bytes))
        .map_err(|e: axum::http::Error| ClientApiError::internal(e))
}
