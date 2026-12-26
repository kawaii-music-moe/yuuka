//! Bot 単位のバックアップ（暗号化パッケージ）の作成と、そこからの Bot 追加。
//!
//! - 暗号鍵は「あらかじめ設定した PIN」から Argon2id で導く。PIN は保存せず、導いた鍵をシステム鍵で
//!   暗号化して `user_backup_keys` に持つ（Google Drive への自動バックアップを PIN 入力なしで作るため）。
//! - パッケージは JSON の封筒（`format = yuuka-bot-backup`）。中身は Bot 1 つ分の行だけを入れた
//!   SQLite を `data/yuuka.db` として ZIP にし、AES-256-GCM で暗号化したもの。封筒に salt を載せるので、
//!   PIN さえ分かれば別のサーバーでも復号できる。暗号文は版 3 から base64、版 2 までは 16 進で、どちらも読める。
//! - 取り込みは新しい Bot として追加する（元の Bot は上書きしない）。整数の主キーは振り直し、
//!   参照列（`todo_id` 等）を対応表で付け替える。Discord トークン・Bot 専用 API キー・共有・
//!   連携の利用許可（MCP・認証情報・Google）・Webhook は引き継がない。

use std::collections::{HashMap, HashSet};
use std::io::{Read as _, Write as _};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use rusqlite::types::Value;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use yuuka_core::{DbError, Limits};
use yuuka_crypto::{
    decrypt_bytes_with_key, derive_user_key, encrypt_bytes_with_key, generate_user_salt,
    SystemCrypto,
};
use yuuka_db::limits::CountsBefore;
use yuuka_db::{map_sqlite, query_all, query_exists, query_opt};
use yuuka_web::Db;

use crate::backup::{
    copy_rows_from_select, copy_schema, embed_legacy_media, table_has_column, zip_single_file,
};

/// 封筒の `format`。
const PACKAGE_FORMAT: &str = "yuuka-bot-backup";
/// 封筒の版。
const PACKAGE_VERSION: u32 = 3;
/// 暗号文を base64 で持つ最初の版。これより前は 16 進。
const BASE64_SINCE: u32 = 3;
/// ZIP 内の SQLite のエントリ名。
const DB_ENTRY: &str = "data/yuuka.db";
/// 鍵長（AES-256）。
const KEY_LEN: usize = 32;

/// パッケージ処理の失敗。`Display` は利用者へそのまま見せられる文にする（DB 失敗を除く）。
#[derive(Debug)]
pub enum BotPackageError {
    /// PIN の形式が不正（6〜12 桁の半角数字ではない）。
    InvalidPin,
    /// PIN が未設定。
    PinNotSet,
    /// PIN が違う（復号に失敗した）。
    WrongPin,
    /// バックアップファイルとして読めない。
    BadPackage(String),
    /// 暗号処理の失敗（乱数・鍵導出など）。
    Crypto,
    /// DB の失敗。
    Db(DbError),
}

impl std::fmt::Display for BotPackageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPin => f.write_str("PINコードは6〜12桁の半角数字で入力してください。"),
            Self::PinNotSet => f.write_str(
                "バックアップ用のPINコードが設定されていません。先にPINコードを設定してください。",
            ),
            Self::WrongPin => f.write_str("PINコードが違うか、ファイルが壊れています。"),
            Self::BadPackage(m) => write!(f, "バックアップファイルを読み込めませんでした（{m}）。"),
            Self::Crypto => f.write_str("暗号処理に失敗しました。"),
            Self::Db(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for BotPackageError {}

impl From<DbError> for BotPackageError {
    fn from(e: DbError) -> Self {
        Self::Db(e)
    }
}

/// PIN の形式（6〜12 桁の半角数字）。
#[must_use]
pub fn valid_pin(pin: &str) -> bool {
    (6..=12).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

// ─── PIN（暗号鍵）の保存と読み出し ────────────────────────────────────────────

/// PIN から導いた暗号鍵と、その salt。
#[derive(Clone)]
pub struct BackupKey {
    key: [u8; KEY_LEN],
    salt: String,
}

impl std::fmt::Debug for BackupKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackupKey").finish_non_exhaustive()
    }
}

/// バックアップ用の PIN を設定（置き換え）する。新しい salt で鍵を導き、システム鍵で暗号化して保存する。
///
/// # Errors
/// PIN 不正で [`BotPackageError::InvalidPin`]、暗号処理・DB 失敗時はそれぞれのエラー。
pub async fn set_backup_pin(
    db: &Db,
    crypto: &SystemCrypto,
    user_id: &str,
    pin: &str,
) -> Result<(), BotPackageError> {
    if !valid_pin(pin) {
        return Err(BotPackageError::InvalidPin);
    }
    let salt = generate_user_salt().map_err(|_| BotPackageError::Crypto)?;
    let key = derive_user_key(pin, &salt).map_err(|_| BotPackageError::Crypto)?;
    let enc = crypto
        .encrypt_text(&hex::encode(key))
        .map_err(|_| BotPackageError::Crypto)?;
    let uid = user_id.to_owned();
    db.writer
        .transaction(move |tx| {
            tx.execute(
                "INSERT INTO user_backup_keys (user_id, salt, key_encrypted, key_iv, key_tag) \
                 VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT(user_id) DO UPDATE SET salt = excluded.salt, \
                   key_encrypted = excluded.key_encrypted, key_iv = excluded.key_iv, \
                   key_tag = excluded.key_tag, updated_at = datetime('now', 'localtime')",
                params![uid, salt, enc.encrypted, enc.iv, enc.auth_tag],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await?;
    Ok(())
}

/// バックアップ用の PIN が設定済みか。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn has_backup_pin(db: &Db, user_id: &str) -> Result<bool, DbError> {
    let uid = user_id.to_owned();
    db.read
        .read(move |conn| {
            query_exists(
                conn,
                "SELECT 1 FROM user_backup_keys WHERE user_id = ?1",
                params![uid],
            )
        })
        .await
}

/// 保存済みの暗号鍵を読み出す（未設定は `None`）。
///
/// # Errors
/// 読み取り・復号失敗時。
pub async fn load_backup_key(
    db: &Db,
    crypto: &SystemCrypto,
    user_id: &str,
) -> Result<Option<BackupKey>, BotPackageError> {
    let uid = user_id.to_owned();
    let row = db
        .read
        .read(move |conn| {
            query_opt(
                conn,
                "SELECT salt, key_encrypted, key_iv, key_tag FROM user_backup_keys \
                 WHERE user_id = ?1",
                params![uid],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                },
            )
        })
        .await?;
    let Some((salt, enc, iv, tag)) = row else {
        return Ok(None);
    };
    let key_hex = crypto
        .decrypt_text(&enc, &iv, &tag)
        .map_err(|_| BotPackageError::Crypto)?;
    let bytes = hex::decode(key_hex).map_err(|_| BotPackageError::Crypto)?;
    let key: [u8; KEY_LEN] = bytes.try_into().map_err(|_| BotPackageError::Crypto)?;
    Ok(Some(BackupKey { key, salt }))
}

/// 所有する Bot（`(id, name)`・作成順）。自動バックアップの対象。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn list_owned_bots(db: &Db, user_id: &str) -> Result<Vec<(String, String)>, DbError> {
    let uid = user_id.to_owned();
    db.read
        .read(move |conn| {
            query_all(
                conn,
                "SELECT id, name FROM bots WHERE user_id = ?1 ORDER BY created_at, id",
                params![uid],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })
        .await
}

// ─── エクスポート ─────────────────────────────────────────────────────────────

/// Bot 1 つ分のエクスポート結果。
#[derive(Debug, Clone)]
pub struct BotExport {
    pub bot_id: String,
    pub bot_name: String,
    /// Bot 1 つ分の行だけを入れた SQLite のバイト列。
    pub database: Vec<u8>,
}

/// Bot に直接ぶら下がり、`bot_id` で絞り込めるテーブル（取り込み対象と揃える）。
/// 共有・連携の利用許可・利用申請・MCP サーバー・Webhook は環境やほかの利用者に依存するため含めない。
const EXPORT_BOT_TABLES: &[&str] = &[
    "bot_guilds",
    "bot_guild_notes",
    "bot_channels",
    "bot_muted_channels",
    "bot_roles",
    "bot_members",
    "bot_context_notes",
    "bot_user_modules",
    "bot_active_personas",
    "context_notes",
    "briefing_configs",
    "budget_limits",
    "report_configs",
    "periodic_reports",
    "message_logs",
    "todos",
    "task_progress_logs",
    "expenses",
    "reminders",
    "planned_payments",
    "schedules",
    "clipboard_entries",
    "contacts",
    "playbooks",
    "playbook_schedules",
    "playbook_runs",
    "synapses",
    "tool_outcomes",
    "topic_tool_stats",
    "day_plan_blocks",
    "timeline_records",
    "timeline_media_assets",
];

/// 所有者の Bot 1 つ分を SQLite バイト列へ抽出する（所有していない・存在しない Bot は `None`）。
///
/// # Errors
/// 一時 DB 作成・コピー失敗時 [`DbError`]。
pub async fn export_bot_database(
    db: &Db,
    owner_id: &str,
    bot_id: &str,
    media_dir: &std::path::Path,
) -> Result<Option<BotExport>, DbError> {
    let (uid, bid) = (owner_id.to_owned(), bot_id.to_owned());
    let media_dir = media_dir.to_path_buf();
    db.read
        .read(move |conn| {
            let name: Option<String> = query_opt(
                conn,
                "SELECT name FROM bots WHERE id = ?1 AND user_id = ?2",
                params![bid, uid],
                |r| r.get(0),
            )?;
            let Some(bot_name) = name else {
                return Ok(None);
            };
            let tmp = tempfile::Builder::new()
                .prefix("yuuka_bot_export_")
                .suffix(".db")
                .tempfile()
                .map_err(|e| DbError::Operation(format!("temp db: {e}")))?;
            {
                let dest = Connection::open(tmp.path()).map_err(map_sqlite)?;
                // 行と DB 内のメディアを 1 つの読み取りスナップショットで揃える。
                conn.execute_batch("BEGIN DEFERRED").map_err(map_sqlite)?;
                let result = export_bot_rows(conn, &dest, &bid).map_err(map_sqlite);
                conn.execute_batch("ROLLBACK").map_err(map_sqlite)?;
                result?;
                embed_legacy_media(&dest, &media_dir)?;
            }
            let database = std::fs::read(tmp.path())
                .map_err(|e| DbError::Operation(format!("read temp db: {e}")))?;
            Ok(Some(BotExport {
                bot_id: bid,
                bot_name,
                database,
            }))
        })
        .await
}

/// スキーマと、Bot 1 つ分の行を送り先へコピーする。
fn export_bot_rows(src: &Connection, dest: &Connection, bot_id: &str) -> rusqlite::Result<()> {
    dest.execute_batch("PRAGMA foreign_keys = OFF;")?;
    copy_schema(src, dest)?;
    copy_rows_from_select(
        src,
        dest,
        "bots",
        "SELECT * FROM bots WHERE id = ?1",
        bot_id,
    )?;
    for table in EXPORT_BOT_TABLES {
        if !table_has_column(src, table, "bot_id")? {
            continue;
        }
        let select = format!("SELECT * FROM {table} WHERE bot_id = ?1");
        copy_rows_from_select(src, dest, table, &select, bot_id)?;
    }
    // bot_id 列を持たない子テーブルは親を介して絞る。
    copy_rows_from_select(
        src,
        dest,
        "todo_tagging",
        "SELECT s.* FROM todo_tagging s JOIN todos t ON t.id = s.todo_id WHERE t.bot_id = ?1",
        bot_id,
    )?;
    copy_rows_from_select(
        src,
        dest,
        "message_attachments",
        "SELECT a.* FROM message_attachments a \
         JOIN message_logs m ON m.id = a.message_log_id WHERE m.bot_id = ?1",
        bot_id,
    )?;
    // この Bot が使う、所有者自身のペルソナ（人格）。公開ペルソナ（他人のもの）は含めない。
    copy_rows_from_select(
        src,
        dest,
        "personas",
        "SELECT p.* FROM personas p JOIN bots b ON b.id = ?1 \
         WHERE p.owner_id = b.user_id AND (p.id = b.persona_id \
           OR p.id = b.recommended_persona_id \
           OR p.id IN (SELECT persona_id FROM bot_active_personas \
                       WHERE bot_id = ?1 AND user_id = b.user_id))",
        bot_id,
    )?;
    Ok(())
}

// ─── 暗号化（封筒） ───────────────────────────────────────────────────────────

/// パッケージの封筒（ダウンロードされるファイルそのもの）。
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackageEnvelope {
    format: String,
    version: u32,
    created_at: String,
    bot_id: String,
    bot_name: String,
    kdf: String,
    cipher: String,
    salt: String,
    iv: String,
    auth_tag: String,
    ciphertext: String,
}

/// エクスポートを ZIP にして暗号化し、封筒（JSON バイト列）にする。CPU を長く使うので、別のスレッドで行う。
///
/// # Errors
/// ZIP・暗号化・JSON 化の失敗時 [`BotPackageError::Crypto`]。
pub async fn seal_bot_package(
    export: BotExport,
    key: BackupKey,
) -> Result<Vec<u8>, BotPackageError> {
    tokio::task::spawn_blocking(move || seal(export, &key))
        .await
        .map_err(|_| BotPackageError::Crypto)?
}

/// [`seal_bot_package`] の本体。写真などで大きくなるので、使い終えたデータは次の段の前に手放す。
fn seal(export: BotExport, key: &BackupKey) -> Result<Vec<u8>, BotPackageError> {
    let zipped =
        zip_single_file(DB_ENTRY, &export.database).map_err(|_| BotPackageError::Crypto)?;
    drop(export.database);
    let encrypted =
        encrypt_bytes_with_key(&key.key, &zipped).map_err(|_| BotPackageError::Crypto)?;
    drop(zipped);
    let ciphertext = BASE64.encode(&encrypted.ciphertext);
    drop(encrypted.ciphertext);
    let envelope = PackageEnvelope {
        format: PACKAGE_FORMAT.to_owned(),
        version: PACKAGE_VERSION,
        created_at: jiff::Timestamp::now()
            .strftime("%Y-%m-%dT%H:%M:%S%.f+00:00")
            .to_string(),
        bot_id: export.bot_id,
        bot_name: export.bot_name,
        kdf: "argon2id-m19456-t2-p1".to_owned(),
        cipher: "aes-256-gcm".to_owned(),
        salt: key.salt.clone(),
        iv: hex::encode(encrypted.iv),
        auth_tag: hex::encode(encrypted.auth_tag),
        ciphertext,
    };
    serde_json::to_vec(&envelope).map_err(|_| BotPackageError::Crypto)
}

/// ダウンロード時のファイル名（`yuuka-bot-<名前>-YYYYMMDD-HHMMSS.yuuka`。名前は英数字等だけ残す）。
#[must_use]
pub fn package_file_name(bot_name: &str) -> String {
    let safe: String = bot_name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    let stamp = jiff::Timestamp::now().strftime("%Y%m%d-%H%M%S").to_string();
    if safe.is_empty() {
        format!("yuuka-bot-{stamp}.yuuka")
    } else {
        format!("yuuka-bot-{safe}-{stamp}.yuuka")
    }
}

/// 封筒を PIN で開き、中の SQLite バイト列を返す。CPU を長く使うので、別のスレッドで行う。
///
/// # Errors
/// 形式不正で [`BotPackageError::BadPackage`]、PIN 違いで [`BotPackageError::WrongPin`]。
pub async fn open_bot_package(
    envelope: serde_json::Value,
    pin: String,
) -> Result<Vec<u8>, BotPackageError> {
    tokio::task::spawn_blocking(move || open(envelope, &pin))
        .await
        .map_err(|_| BotPackageError::Crypto)?
}

/// [`open_bot_package`] の本体。
fn open(envelope: serde_json::Value, pin: &str) -> Result<Vec<u8>, BotPackageError> {
    if !valid_pin(pin) {
        return Err(BotPackageError::InvalidPin);
    }
    let format = envelope
        .get("format")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if format != PACKAGE_FORMAT {
        return Err(BotPackageError::BadPackage(
            "Bot のバックアップファイルではありません".to_owned(),
        ));
    }
    let env: PackageEnvelope = serde_json::from_value(envelope)
        .map_err(|_| BotPackageError::BadPackage("形式が正しくありません".to_owned()))?;
    if env.version > PACKAGE_VERSION {
        return Err(BotPackageError::BadPackage(
            "新しい版のファイルです。サーバーを更新してください".to_owned(),
        ));
    }
    let key = derive_user_key(pin, &env.salt).map_err(|_| BotPackageError::WrongPin)?;
    let zipped = decrypt_envelope(&key, &env).ok_or(BotPackageError::WrongPin)?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zipped))
        .map_err(|_| BotPackageError::BadPackage("ZIP を開けません".to_owned()))?;
    let mut entry = archive
        .by_name(DB_ENTRY)
        .map_err(|_| BotPackageError::BadPackage("データが見つかりません".to_owned()))?;
    let mut database = Vec::new();
    entry
        .read_to_end(&mut database)
        .map_err(|_| BotPackageError::BadPackage("データを読めません".to_owned()))?;
    Ok(database)
}

/// 封筒の暗号文を復号する（版によって暗号文の書き方が違う）。読めなければ `None`。
fn decrypt_envelope(key: &[u8; KEY_LEN], env: &PackageEnvelope) -> Option<Vec<u8>> {
    let ciphertext = if env.version >= BASE64_SINCE {
        BASE64.decode(&env.ciphertext).ok()?
    } else {
        hex::decode(&env.ciphertext).ok()?
    };
    let iv = hex::decode(&env.iv).ok()?;
    let auth_tag = hex::decode(&env.auth_tag).ok()?;
    decrypt_bytes_with_key(key, ciphertext, &iv, &auth_tag).ok()
}

// ─── 取り込み ─────────────────────────────────────────────────────────────────

/// 取り込みで追加した Bot。
#[derive(Debug, Clone)]
pub struct ImportedBot {
    pub id: String,
    pub name: String,
}

/// 取り込むテーブルの規則。
struct TableSpec {
    name: &'static str,
    /// 振り直す整数の主キー列。
    pk: Option<&'static str>,
    /// 付け替える参照列（列名, 参照先テーブル）。
    refs: &'static [(&'static str, &'static str)],
    /// 利用者を表す列（元の所有者は取り込む人へ付け替える）。
    user_col: Option<&'static str>,
    /// 元の所有者以外の利用者の行を、その利用者がこのサーバーに居なくても残すか
    /// （利用者への外部キーが無い会話ログ等。ギルドでの会話を残すため）。
    keep_foreign_users: bool,
}

const fn spec(
    name: &'static str,
    pk: Option<&'static str>,
    refs: &'static [(&'static str, &'static str)],
    user_col: Option<&'static str>,
    keep_foreign_users: bool,
) -> TableSpec {
    TableSpec {
        name,
        pk,
        refs,
        user_col,
        keep_foreign_users,
    }
}

const ID: Option<&str> = Some("id");
const USER: Option<&str> = Some("user_id");

/// 取り込み順（参照先が先）。循環・自己参照は後から付け替える。
const IMPORT_TABLES: &[TableSpec] = &[
    spec("bot_guilds", None, &[], None, false),
    spec("bot_guild_notes", None, &[], None, false),
    spec("bot_channels", None, &[], None, false),
    spec("bot_muted_channels", None, &[], None, false),
    spec("bot_roles", None, &[], None, false),
    spec("bot_members", None, &[], None, false),
    spec("bot_context_notes", None, &[], USER, false),
    spec("bot_user_modules", None, &[], USER, false),
    spec(
        "bot_active_personas",
        None,
        &[("persona_id", "personas")],
        USER,
        false,
    ),
    spec("context_notes", None, &[], USER, false),
    spec("briefing_configs", None, &[], USER, false),
    spec("budget_limits", None, &[], USER, false),
    spec("report_configs", ID, &[], USER, false),
    spec("periodic_reports", ID, &[], USER, false),
    spec("message_logs", ID, &[], USER, true),
    spec(
        "message_attachments",
        ID,
        &[("message_log_id", "message_logs")],
        None,
        false,
    ),
    spec(
        "todos",
        ID,
        &[
            ("parent_id", "todos"),
            ("linked_payment_id", "planned_payments"),
        ],
        USER,
        false,
    ),
    spec("todo_tagging", None, &[("todo_id", "todos")], None, false),
    spec(
        "task_progress_logs",
        ID,
        &[("todo_id", "todos")],
        USER,
        false,
    ),
    spec("expenses", ID, &[], USER, false),
    spec("reminders", ID, &[], USER, false),
    spec(
        "planned_payments",
        ID,
        &[
            ("settled_expense_id", "expenses"),
            ("linked_todo_id", "todos"),
            ("linked_reminder_id", "reminders"),
        ],
        USER,
        false,
    ),
    spec("schedules", ID, &[], USER, false),
    spec("clipboard_entries", ID, &[], USER, false),
    spec("contacts", ID, &[], USER, false),
    spec("playbooks", ID, &[], USER, false),
    spec("playbook_schedules", ID, &[], USER, false),
    spec(
        "playbook_runs",
        ID,
        &[("schedule_id", "playbook_schedules")],
        USER,
        false,
    ),
    spec(
        "synapses",
        ID,
        &[("source_msg_id", "message_logs")],
        USER,
        true,
    ),
    spec(
        "tool_outcomes",
        ID,
        &[("synapse_id", "synapses")],
        USER,
        true,
    ),
    spec("topic_tool_stats", None, &[], USER, true),
    spec("day_plan_blocks", ID, &[("todo_id", "todos")], USER, false),
    spec(
        "timeline_records",
        ID,
        &[("todo_id", "todos"), ("expense_id", "expenses")],
        USER,
        false,
    ),
    spec(
        "timeline_media_assets",
        None,
        &[("record_id", "timeline_records")],
        USER,
        false,
    ),
];

/// bots 行のうち、引き継がない（新しい Bot では空に戻す）列。
const BOT_RESET_COLUMNS: &[&str] = &[
    "discord_token_encrypted",
    "discord_token_iv",
    "discord_token_tag",
    "discord_application_id",
    "discord_username",
    "gemini_api_key_encrypted",
    "gemini_api_key_iv",
    "gemini_api_key_tag",
    "created_at",
    "updated_at",
];

/// 後から付け替える参照（循環・自己参照・後に取り込む表への参照）。
struct Deferred {
    table: &'static str,
    pk_col: &'static str,
    new_pk: i64,
    col: &'static str,
    target: &'static str,
    old_ref: i64,
}

/// 列の情報（送り先テーブル）。
struct ColumnInfo {
    name: String,
    not_null: bool,
    is_pk: bool,
}

fn table_columns(conn: &Connection, table: &str) -> rusqlite::Result<Vec<ColumnInfo>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let rows = stmt.query_map([], |r| {
        Ok(ColumnInfo {
            name: r.get(1)?,
            not_null: r.get::<_, i64>(3)? != 0,
            is_pk: r.get::<_, i64>(5)? != 0,
        })
    })?;
    rows.collect()
}

fn user_exists(conn: &Connection, user_id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT 1 FROM users WHERE id = ?1",
        params![user_id],
        |_| Ok(()),
    )
    .optional()
    .map(|r| r.is_some())
}

fn public_persona_exists(conn: &Connection, id: i64) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT 1 FROM personas WHERE id = ?1 AND is_public = 1",
        params![id],
        |_| Ok(()),
    )
    .optional()
    .map(|r| r.is_some())
}

/// 取り込みの途中経過（主キーの対応表と、後から付け替える参照）。
#[derive(Default)]
struct ImportState {
    maps: HashMap<&'static str, HashMap<i64, i64>>,
    done: HashSet<&'static str>,
    deferred: Vec<Deferred>,
}

impl ImportState {
    fn lookup(&self, table: &str, old: i64) -> Option<i64> {
        self.maps.get(table).and_then(|m| m.get(&old)).copied()
    }
}

/// バックアップ（SQLite バイト列）から新しい Bot を追加する。所有者は `importer_id`。
///
/// # Errors
/// ファイルが Bot 1 つ分になっていない場合 [`BotPackageError::BadPackage`]、利用者ごとの上限を超える場合
/// [`DbError::LimitReached`]（何も取り込まない）、書き込み失敗時 DB エラー。
pub async fn import_bot_database(
    db: &Db,
    importer_id: &str,
    database: Vec<u8>,
    new_bot_id: &str,
) -> Result<ImportedBot, BotPackageError> {
    let mut tmp =
        tempfile::NamedTempFile::new().map_err(|e| BotPackageError::BadPackage(e.to_string()))?;
    tmp.write_all(&database)
        .map_err(|e| BotPackageError::BadPackage(e.to_string()))?;
    let path = tmp.path().to_path_buf();
    let (importer, new_id) = (importer_id.to_owned(), new_bot_id.to_owned());
    let limits = db.limits;
    let outcome = db
        .writer
        .transaction(move |tx| {
            let src =
                Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                    .map_err(map_sqlite)?;
            let before = CountsBefore::take(tx, &limits, &importer)?;
            let imported = import_into(tx, &src, &importer, &new_id)?;
            // 上限を超えたら、エラーを返してトランザクションごと取り消す。
            before.ensure_within(tx, &importer)?;
            check_imported_intervals(tx, &limits, &new_id)?;
            Ok(imported)
        })
        .await?;
    drop(tmp);
    outcome.map_err(BotPackageError::BadPackage)
}

/// 取り込んだ定期実行（マクロ・リマインド・定期報告）が最短間隔を守っているか確かめる。
fn check_imported_intervals(tx: &Connection, limits: &Limits, bot_id: &str) -> Result<(), DbError> {
    if limits.schedule_min_interval_minutes == 0 {
        return Ok(());
    }
    let exprs: Vec<String> = query_all(
        tx,
        "SELECT cron_expression FROM playbook_schedules WHERE bot_id = ?1 \
         UNION SELECT repeat_rule FROM reminders \
           WHERE bot_id = ?1 AND status = 'pending' AND repeat_rule IS NOT NULL \
         UNION SELECT schedule_cron FROM periodic_reports WHERE bot_id = ?1",
        [bot_id],
        |r| r.get(0),
    )?;
    exprs
        .iter()
        .try_for_each(|expr| limits.check_interval(expr))
}

/// 取り込み本体。ファイルの形がおかしいときは書き込む前に `Ok(Err(理由))` を返す。
fn import_into(
    tx: &Connection,
    src: &Connection,
    importer: &str,
    new_bot_id: &str,
) -> Result<Result<ImportedBot, String>, DbError> {
    // 1) 元の Bot 行（ちょうど 1 つのはず）。
    let src_bot_cols: Vec<String> = table_columns(src, "bots")
        .map_err(map_sqlite)?
        .into_iter()
        .map(|c| c.name)
        .collect();
    if src_bot_cols.is_empty() {
        return Ok(Err("Bot の情報が入っていません".to_owned()));
    }
    let bot_rows = read_rows(src, "bots", &src_bot_cols, None).map_err(map_sqlite)?;
    let [bot_row] = bot_rows.as_slice() else {
        return Ok(Err("Bot 1 つ分のバックアップではありません".to_owned()));
    };
    let Some(Value::Text(old_owner)) = bot_row.get("user_id").cloned() else {
        return Ok(Err("Bot の所有者が読めません".to_owned()));
    };
    let bot_name = match bot_row.get("name") {
        Some(Value::Text(n)) => n.clone(),
        _ => "復元した Bot".to_owned(),
    };

    let mut state = ImportState::default();

    // 2) ペルソナ（所有者自身のもの）を取り込む人のものとして複製する（公開はしない）。
    import_personas(tx, src, importer, &mut state).map_err(map_sqlite)?;

    // 3) Bot 行。トークン・API キー・Discord の素性は引き継がない。
    let dest_bot_cols = table_columns(tx, "bots").map_err(map_sqlite)?;
    let mut cols: Vec<String> = Vec::new();
    let mut vals: Vec<Value> = Vec::new();
    for c in &dest_bot_cols {
        if BOT_RESET_COLUMNS.contains(&c.name.as_str()) || !bot_row.contains_key(&c.name) {
            continue;
        }
        let v = match c.name.as_str() {
            "id" => Value::Text(new_bot_id.to_owned()),
            "user_id" => Value::Text(importer.to_owned()),
            "suspended" | "stopped" | "name_linked_to_discord" => Value::Integer(0),
            "persona_id" => {
                resolve_persona(tx, &state, bot_row.get("persona_id"), false).map_err(map_sqlite)?
            }
            "recommended_persona_id" => {
                // 推奨ペルソナは公開ペルソナに限る（複製したものは非公開なので外す）。
                resolve_persona(tx, &state, bot_row.get("recommended_persona_id"), true)
                    .map_err(map_sqlite)?
            }
            name => bot_row.get(name).cloned().unwrap_or(Value::Null),
        };
        cols.push(c.name.clone());
        vals.push(v);
    }
    insert_row(tx, "bots", &cols, &vals, false).map_err(map_sqlite)?;

    // 4) Bot にぶら下がる行。
    for table in IMPORT_TABLES {
        import_table(tx, src, table, &old_owner, importer, new_bot_id, &mut state)
            .map_err(map_sqlite)?;
        state.done.insert(table.name);
    }

    // 5) 後回しにした参照を付け替える（対応が無いものは NULL のまま）。
    for d in &state.deferred {
        if let Some(new_ref) = state.lookup(d.target, d.old_ref) {
            tx.execute(
                &format!(
                    "UPDATE {} SET {} = ?1 WHERE {} = ?2",
                    d.table, d.col, d.pk_col
                ),
                params![new_ref, d.new_pk],
            )
            .map_err(map_sqlite)?;
        }
    }

    // 会話ログの返信先（`log:<行 ID>`）も、新しい行 ID へ付け替える（対応が無いものは NULL）。
    let replies: Vec<(i64, String)> = query_all(
        tx,
        "SELECT id, reply_to_msg_id FROM message_logs \
         WHERE bot_id = ?1 AND reply_to_msg_id LIKE 'log:%'",
        [new_bot_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    for (id, reply_to) in replies {
        let new_ref = reply_to
            .strip_prefix("log:")
            .and_then(|old| old.parse::<i64>().ok())
            .and_then(|old| state.lookup("message_logs", old))
            .map(|new| format!("log:{new}"));
        tx.execute(
            "UPDATE message_logs SET reply_to_msg_id = ?1 WHERE id = ?2",
            params![new_ref, id],
        )
        .map_err(map_sqlite)?;
    }

    // 6) 定期実行は今から数える（書き出してから取り込むまでに過ぎた予定を、取り込んだ直後に実行しない）。
    for table in ["periodic_reports", "playbook_schedules"] {
        tx.execute(
            &format!(
                "UPDATE {table} SET due_from = datetime('now', 'localtime') WHERE bot_id = ?1"
            ),
            params![new_bot_id],
        )
        .map_err(map_sqlite)?;
    }

    Ok(Ok(ImportedBot {
        id: new_bot_id.to_owned(),
        name: bot_name,
    }))
}

type Row = HashMap<String, Value>;

/// `SELECT 列… FROM table [ORDER BY pk]` の全行を読む。
fn read_rows(
    conn: &Connection,
    table: &str,
    cols: &[String],
    order_by: Option<&str>,
) -> rusqlite::Result<Vec<Row>> {
    let order = order_by
        .map(|c| format!(" ORDER BY {c}"))
        .unwrap_or_default();
    let sql = format!("SELECT {} FROM {table}{order}", cols.join(", "));
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let mut map = HashMap::with_capacity(cols.len());
        for (i, c) in cols.iter().enumerate() {
            map.insert(c.clone(), row.get::<_, Value>(i)?);
        }
        out.push(map);
    }
    Ok(out)
}

/// 1 行を挿入する。`ignore` なら一意制約・NOT NULL 違反の行は黙って捨てる。挿入できたら `true`。
fn insert_row(
    conn: &Connection,
    table: &str,
    cols: &[String],
    vals: &[Value],
    ignore: bool,
) -> rusqlite::Result<bool> {
    let verb = if ignore { "INSERT OR IGNORE" } else { "INSERT" };
    let placeholders = (1..=cols.len())
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "{verb} INTO {table} ({}) VALUES ({placeholders})",
        cols.join(", ")
    );
    let n = conn.execute(&sql, rusqlite::params_from_iter(vals.iter()))?;
    Ok(n > 0)
}

/// ペルソナ参照を解決する（複製したペルソナ → その新 ID。無ければ既存の公開ペルソナなら元の ID）。
fn resolve_persona(
    conn: &Connection,
    state: &ImportState,
    value: Option<&Value>,
    public_only: bool,
) -> rusqlite::Result<Value> {
    let Some(Value::Integer(old)) = value else {
        return Ok(Value::Null);
    };
    if !public_only {
        if let Some(new) = state.lookup("personas", *old) {
            return Ok(Value::Integer(new));
        }
    }
    if public_persona_exists(conn, *old)? {
        return Ok(Value::Integer(*old));
    }
    Ok(Value::Null)
}

fn import_personas(
    tx: &Connection,
    src: &Connection,
    importer: &str,
    state: &mut ImportState,
) -> rusqlite::Result<()> {
    let src_cols: Vec<String> = table_columns(src, "personas")?
        .into_iter()
        .map(|c| c.name)
        .collect();
    let dest_cols = table_columns(tx, "personas")?;
    if src_cols.is_empty() || dest_cols.is_empty() {
        return Ok(());
    }
    let rows = read_rows(src, "personas", &src_cols, Some("id"))?;
    let mut map = HashMap::new();
    for row in rows {
        let Some(Value::Integer(old_id)) = row.get("id").cloned() else {
            continue;
        };
        let mut cols = Vec::new();
        let mut vals = Vec::new();
        for c in &dest_cols {
            if c.name == "id" || c.name == "created_at" || c.name == "updated_at" {
                continue;
            }
            let Some(v) = row.get(&c.name) else {
                continue;
            };
            let v = match c.name.as_str() {
                "owner_id" => Value::Text(importer.to_owned()),
                "is_public" => Value::Integer(0),
                _ => v.clone(),
            };
            cols.push(c.name.clone());
            vals.push(v);
        }
        if insert_row(tx, "personas", &cols, &vals, true)? {
            map.insert(old_id, tx.last_insert_rowid());
        }
    }
    state.maps.insert("personas", map);
    state.done.insert("personas");
    Ok(())
}

fn import_table(
    tx: &Connection,
    src: &Connection,
    spec: &TableSpec,
    old_owner: &str,
    importer: &str,
    new_bot_id: &str,
    state: &mut ImportState,
) -> rusqlite::Result<()> {
    let dest_cols = table_columns(tx, spec.name)?;
    let src_names: HashSet<String> = table_columns(src, spec.name)?
        .into_iter()
        .map(|c| c.name)
        .collect();
    if dest_cols.is_empty() || src_names.is_empty() {
        return Ok(());
    }
    // 送り先にも元にもある列だけを扱う（版の違いに耐える）。振り直す主キーは読むが書かない。
    let shared: Vec<&ColumnInfo> = dest_cols
        .iter()
        .filter(|c| src_names.contains(&c.name))
        .collect();
    let read_cols: Vec<String> = shared.iter().map(|c| c.name.clone()).collect();
    let rows = read_rows(src, spec.name, &read_cols, spec.pk)?;
    let mut user_cache: HashMap<String, bool> = HashMap::new();
    let mut map: HashMap<i64, i64> = HashMap::new();

    'rows: for row in rows {
        let old_pk = spec.pk.and_then(|pk| match row.get(pk) {
            Some(Value::Integer(v)) => Some(*v),
            _ => None,
        });
        let mut cols: Vec<String> = Vec::new();
        let mut vals: Vec<Value> = Vec::new();
        let mut pending: Vec<(&'static str, &'static str, i64)> = Vec::new();

        for c in &shared {
            if Some(c.name.as_str()) == spec.pk {
                continue;
            }
            let mut v = row.get(&c.name).cloned().unwrap_or(Value::Null);

            if c.name == "bot_id" {
                v = Value::Text(new_bot_id.to_owned());
            } else if Some(c.name.as_str()) == spec.user_col {
                if let Value::Text(u) = &v {
                    if u == old_owner {
                        v = Value::Text(importer.to_owned());
                    } else if !spec.keep_foreign_users {
                        let cached = user_cache.get(u).copied();
                        let exists = if let Some(e) = cached {
                            e
                        } else {
                            let e = user_exists(tx, u)?;
                            user_cache.insert(u.clone(), e);
                            e
                        };
                        if !exists {
                            continue 'rows;
                        }
                    }
                }
            } else if let Some(&(col, target)) =
                spec.refs.iter().find(|(name, _)| *name == c.name.as_str())
            {
                if let Value::Integer(old_ref) = v {
                    let resolved = if target == "personas" {
                        match resolve_persona(tx, state, Some(&Value::Integer(old_ref)), false)? {
                            Value::Integer(n) => Some(n),
                            _ => None,
                        }
                    } else if target == spec.name {
                        map.get(&old_ref).copied()
                    } else {
                        state.lookup(target, old_ref)
                    };
                    if let Some(n) = resolved {
                        v = Value::Integer(n);
                    } else {
                        // 必須の参照（主キーを兼ねる列を含む）が解決できない行は残せない。
                        if c.not_null || c.is_pk {
                            continue 'rows;
                        }
                        // 参照先がまだ取り込まれていない（自己参照・循環）なら後で付け替える。
                        let later = target == spec.name || !state.done.contains(target);
                        if later && spec.pk.is_some() {
                            pending.push((col, target, old_ref));
                        }
                        v = Value::Null;
                    }
                }
            }
            cols.push(c.name.clone());
            vals.push(v);
        }

        if !insert_row(tx, spec.name, &cols, &vals, true)? {
            continue;
        }
        if let (Some(pk_col), Some(old)) = (spec.pk, old_pk) {
            let new_pk = tx.last_insert_rowid();
            map.insert(old, new_pk);
            for (col, target, old_ref) in pending {
                state.deferred.push(Deferred {
                    table: spec.name,
                    pk_col,
                    new_pk,
                    col,
                    target,
                    old_ref,
                });
            }
        }
    }
    state.maps.insert(spec.name, map);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{open, seal, valid_pin, BackupKey, BotExport};

    fn key_for(pin: &str) -> BackupKey {
        let salt = yuuka_crypto::generate_user_salt().unwrap();
        let key = yuuka_crypto::derive_user_key(pin, &salt).unwrap();
        BackupKey { key, salt }
    }

    #[test]
    fn pin_policy() {
        assert!(valid_pin("123456"));
        assert!(valid_pin("012345678901"));
        assert!(!valid_pin("12345"));
        assert!(!valid_pin("12345a"));
        assert!(!valid_pin("１２３４５６"));
    }

    #[test]
    fn package_roundtrips_with_the_right_pin_only() {
        let export = BotExport {
            bot_id: "bot_1".to_owned(),
            bot_name: "MyBot".to_owned(),
            database: vec![1, 2, 3, 4],
        };
        let sealed = seal(export, &key_for("246810")).unwrap();
        let envelope: serde_json::Value = serde_json::from_slice(&sealed).unwrap();
        assert_eq!(envelope["format"], "yuuka-bot-backup");
        assert_eq!(envelope["version"], 3);
        assert_eq!(envelope["botName"], "MyBot");
        assert_eq!(open(envelope.clone(), "246810").unwrap(), vec![1, 2, 3, 4]);
        assert!(matches!(
            open(envelope, "135790"),
            Err(super::BotPackageError::WrongPin)
        ));
    }

    /// 版 2（暗号文が 16 進）で保存されているバックアップも、そのまま読める。
    /// 見本は、この実装とは別に Node の argon2・AES-GCM で作ったもの。
    #[test]
    fn version_2_packages_still_open() {
        let old = serde_json::json!({
            "format": "yuuka-bot-backup",
            "version": 2,
            "createdAt": "2026-12-01T00:00:00+00:00",
            "botId": "bot_1",
            "botName": "MyBot",
            "kdf": "argon2id-m19456-t2-p1",
            "cipher": "aes-256-gcm",
            "salt": "00112233445566778899aabbccddeeff",
            "iv": "0102030405060708090a0b0c",
            "authTag": "49f21dbee199e311c68b6ca3f1d7812c",
            "ciphertext": concat!(
                "dec1d2fbeb7c9c8a5ee2dff07a7a8814326e5b0725cd11e9059a35ee8bcbba47a06ad53267d930a4",
                "5124d2dfe9bd6cb4644723d3aa929cc69a137a1349cbc7f5cf2735ceb67e370e6a9a1c1c47382387",
                "7a7cbb2ce86c030ce937a156d512eb5b0d614298b6a9e988b2b82732c47f8bdf1aed8f397baa273d",
                "01d07e60dc04e9453a752b56e0205cb4f4ce7ac9e8859c3a0620f2518cae3c3e17",
            ),
        });
        assert_eq!(
            open(old, "246810").unwrap(),
            b"SQLite format 3\0 old backup"
        );
    }

    /// Bot 1 つ分をエクスポートし、別の利用者の新しい Bot として取り込む。主キーは振り直され、
    /// 子テーブルの参照（todo_id 等）・自己参照（parent_id）・ペルソナが付け替わる。
    #[tokio::test]
    async fn export_then_import_remaps_ids_and_owner() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("src.db");
        rusqlite::Connection::open(&path).unwrap();
        let db = yuuka_web::Db::open(&path).unwrap();
        db.writer
            .transaction(|tx| {
                tx.execute_batch(
                    "INSERT INTO users(id,username,salt) VALUES('u','U','x'),('v','V','x');
                     INSERT INTO personas(id,owner_id,name,prompt) VALUES(7,'u','Maid','be polite');
                     INSERT INTO bots(id,user_id,name,persona_id,discord_token_encrypted)
                       VALUES('b','u','MyBot',7,'secret'),('other','u','Other',NULL,NULL);
                     INSERT INTO todos(id,user_id,bot_id,title) VALUES(10,'u','b','parent');
                     INSERT INTO todos(id,user_id,bot_id,title,parent_id) VALUES(11,'u','b','child',10);
                     INSERT INTO todos(id,user_id,bot_id,title) VALUES(12,'u','other','not exported');
                     INSERT INTO task_progress_logs(user_id,bot_id,todo_id,progress) VALUES('u','b',11,50);
                     INSERT INTO message_logs(id,user_id,bot_id,role,content)
                       VALUES(5,'u','b','user','hi'),(6,'guild-member','b','user','yo');
                     INSERT INTO reminders(user_id,bot_id,message,trigger_at,repeat_rule)
                       VALUES('u','b','often','2999-01-01 09:00:00','* * * * *');
                     INSERT INTO playbook_schedules
                         (user_id,bot_id,playbook_name,cron_expression,last_run_at,due_from)
                       VALUES('u','b','daily','0 8 * * *','2020-01-01 08:00:00','2020-01-01 08:00:00');",
                )
                .map_err(yuuka_db::map_sqlite)?;
                Ok(())
            })
            .await
            .unwrap();

        let export = super::export_bot_database(&db, "u", "b", temp.path())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(export.bot_name, "MyBot");
        // 他人の Bot は出せない。
        assert!(super::export_bot_database(&db, "v", "b", temp.path())
            .await
            .unwrap()
            .is_none());

        // 上限を超える取り込みは、途中まで書いた行ごと取り消す。
        for (limits, reason) in [
            (
                yuuka_core::Limits {
                    bots: Some(0),
                    ..Default::default()
                },
                "Bot",
            ),
            (
                yuuka_core::Limits {
                    reminders: Some(0),
                    ..Default::default()
                },
                "リマインド",
            ),
            (
                yuuka_core::Limits {
                    schedule_min_interval_minutes: 5,
                    ..Default::default()
                },
                "間隔",
            ),
        ] {
            let limited = db.clone().with_limits(limits);
            let refused =
                super::import_bot_database(&limited, "v", export.database.clone(), "bot_ng").await;
            assert!(
                matches!(
                    refused,
                    Err(super::BotPackageError::Db(yuuka_core::DbError::LimitReached(m)))
                        if m.contains(reason)
                ),
                "{reason} の上限で断られるはず"
            );
        }
        let leftover: i64 = db
            .read
            .read(|c| {
                c.query_row(
                    "SELECT (SELECT COUNT(*) FROM bots WHERE user_id='v') \
                          + (SELECT COUNT(*) FROM personas WHERE owner_id='v')",
                    [],
                    |r| r.get(0),
                )
                .map_err(yuuka_db::map_sqlite)
            })
            .await
            .unwrap();
        assert_eq!(leftover, 0);

        let bot = super::import_bot_database(&db, "v", export.database, "bot_new")
            .await
            .unwrap();
        assert_eq!(bot.id, "bot_new");

        let rows = db
            .read
            .read(|c| {
                let owner: String = c
                    .query_row("SELECT user_id FROM bots WHERE id='bot_new'", [], |r| {
                        r.get(0)
                    })
                    .map_err(yuuka_db::map_sqlite)?;
                let token: Option<String> = c
                    .query_row(
                        "SELECT discord_token_encrypted FROM bots WHERE id='bot_new'",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(yuuka_db::map_sqlite)?;
                let persona_owner: String = c
                    .query_row(
                        "SELECT p.owner_id FROM bots b JOIN personas p ON p.id=b.persona_id \
                         WHERE b.id='bot_new'",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(yuuka_db::map_sqlite)?;
                let todos: i64 = c
                    .query_row(
                        "SELECT COUNT(*) FROM todos WHERE bot_id='bot_new' AND user_id='v'",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(yuuka_db::map_sqlite)?;
                let child_ok: i64 = c
                    .query_row(
                        "SELECT COUNT(*) FROM todos ch JOIN todos pa ON pa.id=ch.parent_id \
                         WHERE ch.bot_id='bot_new' AND ch.title='child' AND pa.title='parent' \
                           AND pa.bot_id='bot_new'",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(yuuka_db::map_sqlite)?;
                let log_ok: i64 = c
                    .query_row(
                        "SELECT COUNT(*) FROM task_progress_logs l JOIN todos t ON t.id=l.todo_id \
                         WHERE l.bot_id='bot_new' AND t.title='child'",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(yuuka_db::map_sqlite)?;
                let messages: i64 = c
                    .query_row(
                        "SELECT COUNT(*) FROM message_logs WHERE bot_id='bot_new'",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(yuuka_db::map_sqlite)?;
                let counts_from: String = c
                    .query_row(
                        "SELECT due_from FROM playbook_schedules WHERE bot_id='bot_new'",
                        [],
                        |r| r.get(0),
                    )
                    .map_err(yuuka_db::map_sqlite)?;
                Ok((
                    owner,
                    token,
                    persona_owner,
                    todos,
                    child_ok,
                    log_ok,
                    messages,
                    counts_from,
                ))
            })
            .await
            .unwrap();
        assert_eq!(rows.0, "v");
        assert_eq!(rows.1, None, "Discord トークンは引き継がない");
        assert_eq!(rows.2, "v", "ペルソナは取り込む人のものとして複製する");
        assert_eq!(rows.3, 2, "対象 Bot のタスクだけ");
        assert_eq!(rows.4, 1, "parent_id を付け替える");
        assert_eq!(rows.5, 1, "todo_id を付け替える");
        assert_eq!(rows.6, 2, "ギルドの会話ログも残す");
        assert!(
            rows.7.as_str() > "2026",
            "書き出しから取り込みまでに過ぎた予定は実行しない"
        );
    }

    #[test]
    fn rejects_other_formats() {
        let other = serde_json::json!({ "format": "yuuka-bot-package" });
        assert!(matches!(
            open(other, "246810"),
            Err(super::BotPackageError::BadPackage(_))
        ));
    }
}
