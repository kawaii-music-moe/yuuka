//! ユーザー単位バックアップの live 実装（`BackupPort` の実 Drive アップロード・Node `backupService.ts`）。
//!
//! 所有 Bot ごとに、その Bot の行だけを抽出した一時 SQLite を作り、ZIP と暗号化（[`crate::bot_package`]）を
//! してから、ユーザー個人の Google Drive へタイムスタンプ付きの新規ファイルとして置き、
//! `backup_generations` を超える古い世代を消す。Drive との通信は [`crate::drive`] が持つ。
//! リフレッシュトークンは owner の primary アカウント（`user_google_accounts`）から取り、**システム鍵**
//! （[`SystemCrypto::decrypt_text`]）で復号する（[`crate::http::GoogleHttpClient`] と同一のトークン経路）。
//!
//! 結果は Bot ごとに `bot_backup_state` へ記録する。失敗した Bot だけを、間隔を空けて送り直すため
//! （いつ送るかを決めるのは `yuuka-services` の定期処理）。
//!
//! [`SystemCrypto::decrypt_text`]: yuuka_crypto::SystemCrypto::decrypt_text

use std::collections::HashSet;
use std::io::Write as _;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use jiff::ZonedDateTime;
use rusqlite::{params, Connection};
use yuuka_core::datetime::{local_to_db, local_to_db_after};
use yuuka_core::DbError;
use yuuka_crypto::SystemCrypto;
use yuuka_db::{map_sqlite, query_all, query_opt};
use yuuka_web::Db;

use crate::bot_package::{self, BackupKey};
use crate::drive::DriveFolder;
use crate::ports::{BackupOutcome, BackupPort, BackupReport, GoogleError};
use crate::repo;

/// バックアップファイル名のプレフィックス（Node `BACKUP_PREFIX`）。
const BACKUP_PREFIX: &str = "yuuka_backup_";
/// 失敗したあと、次に試すまでの時間。使い切ったら、最後の値を繰り返す。
const RETRY_HOURS: [i64; 4] = [1, 3, 8, 24];
/// 手動のバックアップの終わりを、画面の要求を待たせたまま待つ時間。手前のプロキシの上限（nginx の既定は
/// 60 秒）より短くする。
const MANUAL_WAIT: Duration = Duration::from_secs(45);

/// ユーザーデータが分離されているテーブル群（Node `USER_SCOPED_TABLES`・backupService.ts:29-49）。
///
/// 各要素は `(テーブル名, 絞り込み列名)`。**Node からそのまま写した 18 テーブル**（順序も一致）。列は
/// `SELECT *` で保持順にコピーする。
///
/// 絞り込み列はほとんどが `user_id` だが、`personas`（`crates/yuuka-db/migrations/V17__baseline.sql`）
/// のみ実スキーマの列名が `owner_id`。以前は一律 `user_id` 決め打ちだったため `personas` の
/// `prepare` が常に `no such column: user_id` で失敗し、`copy_rows` のテーブル不在 skip 経路に
/// 巻き込まれて**無条件でスキップ**されていた＝バックアップに一度も persona データが含まれていな
/// かった（#50 の FK 修正を調査中に発覚した別バグ）。他の全テーブルは `crates/yuuka-db/migrations/
/// *.sql` 全体に対して列名を確認済み（`user_id` で一致）。
const USER_SCOPED_TABLES: &[(&str, &str)] = &[
    ("personas", "owner_id"),
    ("bot_active_personas", "user_id"),
    ("message_logs", "user_id"),
    ("timeline_records", "user_id"),
    ("day_plan_blocks", "user_id"),
    ("todos", "user_id"),
    ("schedules", "user_id"),
    ("reminders", "user_id"),
    ("expenses", "user_id"),
    ("budget_limits", "user_id"),
    ("planned_payments", "user_id"),
    ("playbooks", "user_id"),
    ("playbook_schedules", "user_id"),
    ("playbook_runs", "user_id"),
    ("clipboard_entries", "user_id"),
    ("contacts", "user_id"),
    ("credentials", "user_id"),
    ("webhook_endpoints", "user_id"),
    ("webhook_deliveries", "user_id"),
    ("report_configs", "user_id"),
    ("periodic_reports", "user_id"),
    ("mcp_servers", "user_id"),
];

/// `user_id` が主キーの単一行テーブル（Node `USER_KEYED_TABLES`・backupService.ts:52）。
/// 要素は [`USER_SCOPED_TABLES`] と同じく `(テーブル名, 絞り込み列名)`。
const USER_KEYED_TABLES: &[(&str, &str)] = &[
    ("context_notes", "user_id"),
    ("briefing_configs", "user_id"),
];

/// 所有 Bot に直接ぶら下がるテーブル。共有ユーザーがその Bot 上で作った履歴・業務データも、
/// Bot 単位の移行で欠落しないよう `bots.user_id` を介して抽出する。
const BOT_SCOPED_TABLES: &[&str] = &[
    "bot_shares",
    "bot_context_notes",
    "bot_guild_notes",
    "bot_guilds",
    "bot_members",
    "bot_channels",
    "bot_muted_channels",
    "bot_credential_access",
    "bot_google_account",
    "bot_mcp_access",
    "bot_active_personas",
    "bot_member_requests",
    "bot_roles",
    "bot_user_modules",
    "bot_voices",
    "message_logs",
    "todos",
    "schedules",
    "reminders",
    "expenses",
    "budget_limits",
    "planned_payments",
    "playbooks",
    "playbook_schedules",
    "playbook_runs",
    "clipboard_entries",
    "contacts",
    "mcp_servers",
    "context_notes",
    "briefing_configs",
    "report_configs",
    "periodic_reports",
    "tool_outcomes",
    "topic_tool_stats",
    "synapses",
    "task_progress_logs",
    "day_plan_blocks",
    "timeline_records",
];

/// ユーザーのバックアップ設定（Node `getUserBackupConfig`・`users` 行）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupConfig {
    pub enabled: bool,
    pub interval_hours: i64,
    pub generations: i64,
    pub folder_id: Option<String>,
    pub last_run_at: Option<String>,
}

/// Google Drive バックアップの live 実装（`BackupPort`）。
///
/// [`crate::http::GoogleHttpClient`] とトークン経路（primary アカウントの復号リフレッシュトークン →
/// アクセストークン）を共有する。共有 `reqwest::Client` / `Arc<SystemCrypto>` / `Db` を注入する。
#[derive(Clone)]
pub struct GoogleBackupClient {
    client_id: String,
    client_secret: String,
    crypto: Arc<SystemCrypto>,
    db: Db,
    http: reqwest::Client,
    media_dir: std::path::PathBuf,
    /// バックアップを動かしている利用者（手動と定期が重ならないようにする）。
    running: Arc<Mutex<HashSet<String>>>,
}

impl std::fmt::Debug for GoogleBackupClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoogleBackupClient")
            .field("configured", &!self.client_id.is_empty())
            .finish_non_exhaustive()
    }
}

impl GoogleBackupClient {
    /// live バックアップクライアントを組み立てる（`main` から設定と共有ハンドルを注入する）。
    #[must_use]
    pub fn new(
        client_id: String,
        client_secret: String,
        crypto: Arc<SystemCrypto>,
        db: Db,
        http: reqwest::Client,
    ) -> Self {
        Self {
            client_id,
            client_secret,
            crypto,
            db,
            http,
            media_dir: std::path::PathBuf::from("data/media"),
            running: Arc::default(),
        }
    }

    /// Use the same legacy media directory as the timeline HTTP routes.
    #[must_use]
    pub fn with_media_dir(mut self, media_dir: std::path::PathBuf) -> Self {
        self.media_dir = media_dir;
        self
    }

    /// primary アカウントの復号済みリフレッシュトークンからアクセストークンを得る（`GoogleHttpClient`
    /// と同一のトークン経路）。
    ///
    /// # Errors
    /// アカウント不在 / 復号失敗 / 上流失敗時 [`GoogleError`]。
    async fn access_token_for(&self, user_id: &str) -> Result<String, GoogleError> {
        let tokens = repo::get_primary_account_tokens(&self.db, user_id)
            .await
            .map_err(|e| GoogleError::Upstream(e.to_string()))?
            .ok_or(GoogleError::NotConfigured)?;
        let (account_id, enc, iv, tag) = tokens;
        crate::http::TokenRefresher {
            db: &self.db,
            crypto: &self.crypto,
            http: &self.http,
            client_id: &self.client_id,
            client_secret: &self.client_secret,
        }
        .access_token(account_id, &enc, &iv, &tag)
        .await
    }

    /// 所有 Bot をバックアップする。`only` があれば、その Bot だけ。
    ///
    /// 1 つの Bot が失敗しても、残りは続ける。`at` はこの回の時刻で、Bot ごとの結果と一緒に記録する。
    ///
    /// # Errors
    /// どの Bot も送れない理由（無効・PIN 未設定・連携切れ）があるとき [`GoogleError`]。
    pub async fn back_up(
        &self,
        user_id: &str,
        only: Option<&[String]>,
        at: &ZonedDateTime,
    ) -> Result<BackupOutcome, GoogleError> {
        let Some(_running) = Running::start(&self.running, user_id) else {
            return Ok(BackupOutcome::AlreadyRunning);
        };
        let config = read_backup_config(&self.db, user_id)
            .await
            .map_err(upstream)?
            .filter(|config| config.enabled)
            .ok_or(GoogleError::NotConfigured)?;
        let key = bot_package::load_backup_key(&self.db, &self.crypto, user_id)
            .await
            .map_err(upstream)?
            .ok_or_else(|| upstream("backup PIN is not set"))?;
        let bots = bot_package::list_owned_bots(&self.db, user_id)
            .await
            .map_err(upstream)?;

        let mut report = BackupReport::default();
        for (bot_id, name) in bots {
            if only.is_some_and(|only| !only.contains(&bot_id)) {
                continue;
            }
            let uploaded = match self.back_up_bot(user_id, &bot_id, &key, &config).await {
                Ok(Some(url)) => {
                    report.url = url;
                    report.uploaded += 1;
                    true
                }
                // 作る前に消された Bot。
                Ok(None) => continue,
                // 連携し直すまで、どの Bot も送れない。
                Err(e @ (GoogleError::InvalidGrant | GoogleError::NotConfigured)) => return Err(e),
                Err(e) => {
                    tracing::warn!(user = %user_id, bot = %bot_id, error = ?e, "⚠️ [Backup] Bot のバックアップに失敗");
                    report.failed.push(name);
                    false
                }
            };
            if let Err(e) = record_result(&self.db, &bot_id, uploaded, at).await {
                tracing::warn!(bot = %bot_id, error = %e, "⚠️ [Backup] Bot ごとの結果を記録できませんでした");
            }
        }
        if let Err(e) = touch_backup_last_run(&self.db, user_id, at).await {
            tracing::warn!(user = %user_id, error = %e, "⚠️ [Backup] last_run 更新に失敗");
        }
        Ok(BackupOutcome::Finished(report))
    }

    /// Bot 1 つ分を作って置き、古い世代を消す。返り値は置いたファイルの URL（Bot が無ければ `None`）。
    async fn back_up_bot(
        &self,
        user_id: &str,
        bot_id: &str,
        key: &BackupKey,
        config: &BackupConfig,
    ) -> Result<Option<String>, GoogleError> {
        // アクセストークンは 1 時間で切れるので、Bot ごとに取り直す。
        let access_token = self.access_token_for(user_id).await?;
        let Some(export) =
            bot_package::export_bot_database(&self.db, user_id, bot_id, &self.media_dir)
                .await
                .map_err(upstream)?
        else {
            return Ok(None);
        };
        let package = bot_package::seal_bot_package(export, key.clone())
            .await
            .map_err(upstream)?;
        let folder = DriveFolder {
            http: &self.http,
            access_token: &access_token,
            folder_id: config.folder_id.as_deref().filter(|f| !f.is_empty()),
        };
        let file_name = backup_file_name(bot_id, ZonedDateTime::now().datetime());
        let url = folder.upload(&file_name, &package).await?;
        folder
            .prune(&bot_backup_prefix(bot_id), config.generations)
            .await;
        Ok(Some(url))
    }
}

/// 利用者 1 人につき 1 つだけ動かすための印。落とすと外れる。
struct Running {
    users: Arc<Mutex<HashSet<String>>>,
    user_id: String,
}

impl Running {
    /// すでに動いていれば `None`。
    fn start(users: &Arc<Mutex<HashSet<String>>>, user_id: &str) -> Option<Self> {
        let added = users
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(user_id.to_owned());
        added.then(|| Self {
            users: Arc::clone(users),
            user_id: user_id.to_owned(),
        })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.users
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.user_id);
    }
}

fn upstream(e: impl std::fmt::Display) -> GoogleError {
    GoogleError::Upstream(e.to_string())
}

#[async_trait]
impl BackupPort for GoogleBackupClient {
    /// 所有 Bot をすべてバックアップする。[`MANUAL_WAIT`] で終わらなければ、続けたまま先に返る。
    ///
    /// 別のタスクで動かすので、呼び出し側の要求が切れても、送信は途中で止まらない。
    async fn run_backup(&self, user_id: &str) -> Result<BackupOutcome, GoogleError> {
        let client = self.clone();
        let user_id = user_id.to_owned();
        let mut run = tokio::spawn(async move {
            let result = client.back_up(&user_id, None, &ZonedDateTime::now()).await;
            if let Err(e) = &result {
                tracing::warn!(user = %user_id, error = ?e, "⚠️ [Backup] 手動バックアップに失敗");
            }
            result
        });
        match tokio::time::timeout(MANUAL_WAIT, &mut run).await {
            Ok(finished) => finished.map_err(upstream)?,
            Err(_) => Ok(BackupOutcome::Continuing),
        }
    }
}

/// 本人のアカウント設定・所有 Bot とその業務データだけを SQLite バイト列へ抽出する。
/// Google Drive バックアップと PIN 付き移行パッケージが同じ抽出規則を共有するための入口。
pub async fn export_user_database(db: &Db, user_id: &str) -> Result<Vec<u8>, DbError> {
    export_user_database_with_media_dir(db, user_id, std::path::Path::new("data/media")).await
}

/// Embed legacy disk media into the exported SQLite alongside all V29 media bytes.
/// A missing referenced legacy file fails the backup instead of claiming a complete archive.
pub async fn export_user_database_with_media_dir(
    db: &Db,
    user_id: &str,
    media_dir: &std::path::Path,
) -> Result<Vec<u8>, DbError> {
    let uid = user_id.to_owned();
    let media_dir = media_dir.to_path_buf();
    db.read
        .read(move |conn| {
            let tmp = tempfile::Builder::new()
                .prefix("yuuka_export_")
                .suffix(".db")
                .tempfile()
                .map_err(|e| DbError::Operation(format!("temp db: {e}")))?;
            let tmp_path = tmp.path().to_path_buf();
            {
                let dest = Connection::open(&tmp_path).map_err(map_sqlite)?;
                // Keep metadata and DB-resident bytes in one read snapshot.
                conn.execute_batch("BEGIN DEFERRED").map_err(map_sqlite)?;
                let result = export_user_data(conn, &dest, &uid).map_err(map_sqlite);
                conn.execute_batch("ROLLBACK").map_err(map_sqlite)?;
                result?;
                embed_legacy_media(&dest, &media_dir)?;
            }
            std::fs::read(&tmp_path).map_err(|e| DbError::Operation(format!("read temp db: {e}")))
        })
        .await
}

/// Read media from the completed export, avoiding a second live DB/filesystem snapshot.
pub fn exported_timeline_media(database: &[u8]) -> Result<Vec<(String, Vec<u8>)>, DbError> {
    let mut tmp = tempfile::NamedTempFile::new().map_err(|e| DbError::Operation(e.to_string()))?;
    tmp.write_all(database)
        .map_err(|e| DbError::Operation(e.to_string()))?;
    let conn = Connection::open(tmp.path()).map_err(map_sqlite)?;
    let media: Vec<(String, Vec<u8>)> = query_all(
        &conn,
        "SELECT filename,bytes FROM timeline_media_assets GROUP BY filename ORDER BY filename",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if media.iter().any(|(name, _)| {
        name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..")
    }) {
        return Err(DbError::Operation(
            "バックアップ対象のメディア名が不正です。".to_owned(),
        ));
    }
    Ok(media)
}

/// Convert only the exported snapshot's referenced legacy files to transactional DB media.
pub(crate) fn embed_legacy_media(
    dest: &Connection,
    media_dir: &std::path::Path,
) -> Result<(), DbError> {
    if !table_has_column(dest, "timeline_media_assets", "bytes").map_err(map_sqlite)? {
        return Ok(());
    }
    let rows = query_all(dest, "SELECT r.id,r.media_path,r.user_id,r.bot_id FROM timeline_records r \
        WHERE r.media_path IS NOT NULL AND NOT EXISTS(SELECT 1 FROM timeline_media_assets a WHERE a.record_id=r.id)", [], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
    for (id, filename, uid, bid) in rows {
        if filename.is_empty()
            || filename.contains('/')
            || filename.contains('\\')
            || filename.contains("..")
        {
            return Err(DbError::Operation(
                "バックアップ対象のメディア名が不正です。".to_owned(),
            ));
        }
        let root = media_dir
            .canonicalize()
            .map_err(|_| DbError::Operation("メディア保存先を読み込めませんでした。".to_owned()))?;
        let path = root.join(&filename).canonicalize().map_err(|_| {
            DbError::Operation("バックアップ対象のメディアが見つかりません。".to_owned())
        })?;
        if !path.starts_with(&root) {
            return Err(DbError::Operation(
                "メディアが保存先の外にあります。".to_owned(),
            ));
        }
        let bytes = std::fs::read(path)
            .map_err(|_| DbError::Operation("メディアのバックアップに失敗しました。".to_owned()))?;
        dest.execute("INSERT INTO timeline_media_assets(record_id,filename,mime_type,bytes,user_id,bot_id) VALUES(?1,?2,'application/octet-stream',?3,?4,?5)",
            rusqlite::params![id,filename,bytes,uid,bid]).map_err(map_sqlite)?;
    }
    Ok(())
}

// ─── 純ロジック（テスト対象） ──────────────────────────────────────────────────

/// データベーススキーマ + 当該ユーザーのデータのみを送り先 SQLite へエクスポートする（Node `exportUserData`）。
///
/// スキーマ: `sqlite_master` の table/index 定義（FTS5 仮想テーブル・内部シャドウ・`sqlite_%` は除外）。
/// データ: `users WHERE discord_id`、[`USER_SCOPED_TABLES`] + [`USER_KEYED_TABLES`]（各テーブルごとの
/// 絞り込み列で `WHERE`）、`bots WHERE user_id`。テーブル不在は skip（Node try/catch）。`SELECT *` の
/// 列順を保って INSERT する。
///
/// # Errors
/// スキーマ/データコピーの SQL 失敗時 [`rusqlite::Error`]（テーブル不在の skip は含まない。列名不一致
/// 等のテーブル不在以外の `prepare` 失敗は [`copy_rows`] が伝播する）。
fn export_user_data(src: &Connection, dest: &Connection, user_id: &str) -> rusqlite::Result<()> {
    // 0) 外部キー制約を無効化する。`rusqlite` の `bundled` feature は
    //    `-DSQLITE_DEFAULT_FOREIGN_KEYS=1` でビルドされるため、`dest`（新規接続）は既定で FK が
    //    有効になる。本人分だけを抽出コピーする都合上 `users` → ユーザースコープ各テーブル →
    //    `bots` の順で INSERT するが、この並びでは `bots(id)` 等を参照する行が親より先に入り
    //    `FOREIGN KEY constraint failed` になる（#50・本番の毎時バックアップ失敗）。コピー先は
    //    一貫したスナップショット（親行は最終的に必ず入る）であり、FK を切るのは検証を後回しに
    //    するだけでデータそのものは欠落しない＝リストア可能なコピーのまま保たれる。
    dest.execute_batch("PRAGMA foreign_keys = OFF;")?;

    // 1) スキーマ（table/index 定義）をコピー。
    copy_schema(src, dest)?;

    // 2) 本人分の行を INSERT（`SELECT *` の列順を保つ）。
    export_user_rows(src, dest, user_id)
}

/// スキーマ（table/index 定義）を送り先へコピーする。個々の失敗は skip（Node の per-statement try/catch）。
/// FTS5 仮想テーブル・内部シャドウ・`sqlite_%` は除外する。
pub(crate) fn copy_schema(src: &Connection, dest: &Connection) -> rusqlite::Result<()> {
    let schema: Vec<String> = {
        let mut stmt = src.prepare(
            "SELECT sql FROM sqlite_master \
             WHERE type IN ('table', 'index') AND sql IS NOT NULL \
               AND name NOT LIKE 'sqlite_%' \
               AND name NOT LIKE 'message_logs_fts%'",
        )?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    for sql in &schema {
        // 壊れた/重複定義は skip（Node `console.warn` して継続）。
        let _ = dest.execute_batch(sql);
    }
    Ok(())
}

/// 本人分の行（ユーザー設定・ユーザースコープ・所有 Bot の業務データ）をコピーする。
fn export_user_rows(src: &Connection, dest: &Connection, user_id: &str) -> rusqlite::Result<()> {
    copy_rows(src, dest, "users", "id", user_id)?;
    for (table, where_col) in USER_SCOPED_TABLES.iter().chain(USER_KEYED_TABLES) {
        copy_rows(src, dest, table, where_col, user_id)?;
    }
    for table in BOT_SCOPED_TABLES {
        if !table_has_column(src, table, "bot_id")? {
            continue;
        }
        let select = format!(
            "SELECT t.* FROM {table} t JOIN bots b ON b.id = t.bot_id WHERE b.user_id = ?1"
        );
        copy_rows_from_select(src, dest, table, &select, user_id)?;
    }
    // V28: tag provenance/opt-out belong to the same exported todos (personal or owned Bot).
    copy_rows_from_select(
        src,
        dest,
        "todo_tagging",
        "SELECT s.* FROM todo_tagging s JOIN todos t ON t.id=s.todo_id
         WHERE t.user_id=?1 OR EXISTS (SELECT 1 FROM bots b WHERE b.id=t.bot_id AND b.user_id=?1)",
        user_id,
    )?;
    // V22: 添付には user_id 列がない。親の message_logs を介して本人分だけをコピーする。
    // これを省くと返信本文は復元できても、グラフ等のファイル実体が失われる。
    copy_rows_from_select(
        src,
        dest,
        "message_attachments",
        "SELECT a.* FROM message_attachments a \
         JOIN message_logs m ON m.id = a.message_log_id \
         LEFT JOIN bots b ON b.id = m.bot_id \
         WHERE m.user_id = ?1 OR b.user_id = ?1",
        user_id,
    )?;
    copy_rows_from_select(
        src,
        dest,
        "timeline_media_assets",
        "SELECT a.* FROM timeline_media_assets a JOIN timeline_records r ON r.id=a.record_id \
         LEFT JOIN bots b ON b.id=r.bot_id WHERE r.user_id=?1 OR b.user_id=?1",
        user_id,
    )?;
    copy_rows(src, dest, "bots", "user_id", user_id)?;
    // Preserve R13 lifecycle cleanup in the exported database too.
    let mut triggers = src.prepare("SELECT sql FROM sqlite_master WHERE type='trigger' AND name IN ('timeline_media_user_delete','timeline_media_bot_delete')")?;
    for sql in triggers.query_map([], |r| r.get::<_, String>(0))? {
        dest.execute_batch(&sql?)?;
    }
    Ok(())
}

/// 古いスキーマや最小テストスキーマに対象列が無い場合は、その抽出経路だけを省略する。
pub(crate) fn table_has_column(
    conn: &Connection,
    table: &str,
    column: &str,
) -> rusqlite::Result<bool> {
    let sql = format!("PRAGMA table_info({table})");
    let mut stmt = conn.prepare(&sql)?;
    let names = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for name in names {
        if name? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `prepare` 失敗が「対象テーブルが存在しない」ことによるものか判定する。
///
/// [`copy_rows`] はテーブル不在（古いスキーマ等）だけを意図的に skip する。それ以外の `prepare` 失敗
/// （列名の不一致など）は実装上のバグの可能性が高く、握り潰すと `personas`/`owner_id`（#50 の FK 修正
/// を調査中に発覚）のように**エラーにもならず静かにデータが欠落**するため、区別して伝播させる。
/// SQLite のエラーメッセージ文言（`"no such table: <name>"`）で判定する（`rusqlite::Error` の
/// variant はテーブル不在は [`rusqlite::Error::SqliteFailure`]、列名不一致は
/// [`rusqlite::Error::SqlInputError`] と実際には分かれるが、文言の方が SQLite 側の安定した契約のため
/// こちらに依る）。
fn is_missing_table(err: &rusqlite::Error) -> bool {
    err.to_string().starts_with("no such table:")
}

/// `SELECT * FROM {table} WHERE {where_col} = ?` の全行を送り先へコピーする（Node `copyRows`）。
/// テーブル不在（prepare 失敗）は skip（Node の try/catch return）。列名は `SELECT *` の順を保つ。
///
/// # Errors
/// INSERT の SQL 失敗時、およびテーブル不在以外の `prepare` 失敗（列名不一致等のスキーマ不整合）
/// 時に [`rusqlite::Error`]（テーブル不在の `prepare` 失敗のみ `Ok(())` へ握る）。
fn copy_rows(
    src: &Connection,
    dest: &Connection,
    table: &str,
    where_col: &str,
    user_id: &str,
) -> rusqlite::Result<()> {
    let select = format!("SELECT * FROM {table} WHERE {where_col} = ?1");
    copy_rows_from_select(src, dest, table, &select, user_id)
}

/// `user_id` を 1 パラメータに取る SELECT の結果を、同名テーブルへ型を保ってコピーする。
/// V22 の添付のように所有者を親テーブル経由で絞る場合にも使う。
pub(crate) fn copy_rows_from_select(
    src: &Connection,
    dest: &Connection,
    table: &str,
    select: &str,
    user_id: &str,
) -> rusqlite::Result<()> {
    let mut stmt = match src.prepare(select) {
        Ok(stmt) => stmt,
        // テーブル不在は skip（Node の catch return）。
        Err(e) if is_missing_table(&e) => return Ok(()),
        // それ以外（列名不一致など）は握り潰さず、警告ログの上で伝播させる（データ欠落を隠さない）。
        Err(e) => {
            tracing::warn!(
                table = %table, error = %e,
                "⚠️ [Backup] テーブルのエクスポートに失敗（スキーマ不整合の可能性）"
            );
            return Err(e);
        }
    };
    let columns: Vec<String> = stmt.column_names().map(str::to_owned).collect();
    if columns.is_empty() {
        return Ok(());
    }
    let col_list = columns.join(", ");
    let placeholders = (1..=columns.len())
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    // user scope と owned-bot scope の両方に該当する行は重複するため冪等にコピーする。
    let insert = format!("INSERT OR IGNORE INTO {table} ({col_list}) VALUES ({placeholders})");

    let col_count = columns.len();
    let mut rows = stmt.query([user_id])?;
    while let Some(row) = rows.next()? {
        // 各セルを rusqlite の動的値として読み、そのまま INSERT する（型を保持）。
        let values: Vec<rusqlite::types::Value> = (0..col_count)
            .map(|i| row.get::<_, rusqlite::types::Value>(i))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let params = rusqlite::params_from_iter(values.iter());
        dest.execute(&insert, params)?;
    }
    Ok(())
}

/// Bot ごとのバックアップファイル名の接頭辞（`yuuka_backup_<botId>_`）。世代管理の単位になる。
fn bot_backup_prefix(bot_id: &str) -> String {
    format!("{BACKUP_PREFIX}{bot_id}_")
}

/// タイムスタンプ付きバックアップファイル名（`yuuka_backup_<botId>_YYYYMMDD_HHMMSS.yuuka`）。
/// 中身は Bot 単位の暗号化パッケージで、管理画面の「バックアップから Bot を追加」でそのまま読める。
#[must_use]
fn backup_file_name(bot_id: &str, now: jiff::civil::DateTime) -> String {
    format!(
        "{}{:04}{:02}{:02}_{:02}{:02}{:02}.yuuka",
        bot_backup_prefix(bot_id),
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
    )
}

/// 単一ファイルを deflate ZIP にして返す（Node `archiver` の `archive.file(..., { name })` 相当）。
///
/// # Errors
/// ZIP 書き込み失敗時 [`zip::result::ZipError`]。
pub(crate) fn zip_single_file(name: &str, bytes: &[u8]) -> Result<Vec<u8>, zip::result::ZipError> {
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buf);
        let options: zip::write::FileOptions<'_, '_, ()> =
            zip::write::FileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        writer.start_file(name, options)?;
        writer.write_all(bytes)?;
        writer.finish()?;
    }
    Ok(buf.into_inner())
}

// ─── バックアップ設定の read/write（Node `getUserBackupConfig` / `touchBackupLastRun`） ──────────

/// ユーザーのバックアップ設定を読む（Node `getUserBackupConfig`・`users` 行・不在は `None`）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn read_backup_config(db: &Db, user_id: &str) -> Result<Option<BackupConfig>, DbError> {
    let user_id = user_id.to_owned();
    db.read
        .read(move |conn| {
            query_opt(
                conn,
                "SELECT backup_enabled, backup_interval_hours, backup_generations, \
                        backup_folder_id, backup_last_run_at \
                 FROM users WHERE id = ?1",
                [user_id],
                |r| {
                    Ok(BackupConfig {
                        enabled: r.get::<_, i64>(0)? != 0,
                        interval_hours: r.get(1)?,
                        generations: r.get(2)?,
                        folder_id: r.get(3)?,
                        last_run_at: r.get(4)?,
                    })
                },
            )
        })
        .await
}

/// Bot 1 つ分の結果を記録する。送れたら `at` を前回の実行にし、失敗したら次に試す時刻を延ばす。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
async fn record_result(
    db: &Db,
    bot_id: &str,
    uploaded: bool,
    at: &ZonedDateTime,
) -> Result<(), DbError> {
    let bot_id = bot_id.to_owned();
    let at = at.clone();
    db.writer
        .transaction(move |tx| {
            if uploaded {
                tx.execute(
                    "INSERT INTO bot_backup_state (bot_id, last_run_at) VALUES (?1, ?2) \
                     ON CONFLICT(bot_id) DO UPDATE SET last_run_at = excluded.last_run_at, \
                       failures = 0, retry_at = NULL",
                    params![bot_id, local_to_db(&at)],
                )
                .map_err(map_sqlite)?;
                return Ok(());
            }
            let failures: i64 = query_opt(
                tx,
                "SELECT failures FROM bot_backup_state WHERE bot_id = ?1",
                params![bot_id],
                |r| r.get(0),
            )?
            .unwrap_or(0);
            let retry_at = local_to_db_after(&at, retry_hours(failures) * 60);
            tx.execute(
                "INSERT INTO bot_backup_state (bot_id, failures, retry_at) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(bot_id) DO UPDATE SET failures = excluded.failures, \
                   retry_at = excluded.retry_at",
                params![bot_id, failures + 1, retry_at],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// これまでに続けて `failures` 回失敗した Bot が、今回も失敗したときに待つ時間。
fn retry_hours(failures: i64) -> i64 {
    usize::try_from(failures)
        .ok()
        .and_then(|n| RETRY_HOURS.get(n))
        .or(RETRY_HOURS.last())
        .copied()
        .unwrap_or(24)
}

/// 利用者の最終実行の時刻（管理画面に出る）を `at` にする。失敗したままの Bot があるうちは変えない。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
async fn touch_backup_last_run(db: &Db, user_id: &str, at: &ZonedDateTime) -> Result<(), DbError> {
    let user_id = user_id.to_owned();
    let at = local_to_db(at);
    db.writer
        .execute(move |conn| {
            conn.execute(
                "UPDATE users SET backup_last_run_at = ?2, \
                        updated_at = datetime('now','localtime') \
                 WHERE id = ?1 AND NOT EXISTS (\
                   SELECT 1 FROM bot_backup_state s JOIN bots b ON b.id = s.bot_id \
                    WHERE b.user_id = ?1 AND s.failures > 0)",
                params![user_id, at],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    use rusqlite::Connection;
    use yuuka_test_support::TestDb;

    use super::{
        backup_file_name, bot_backup_prefix, copy_rows, export_user_data, is_missing_table,
        record_result, retry_hours, touch_backup_last_run, zip_single_file, Running, BACKUP_PREFIX,
    };

    /// 最小スキーマ（users / todos / message_logs / message_logs_fts / bots / personas）を持つソース DB を作る。
    ///
    /// `personas` は実スキーマ（`crates/yuuka-db/migrations/V17__baseline.sql`）と同じく `owner_id` 列
    /// でユーザーへ紐づく（他テーブルは `user_id`）。#50 の調査で発覚した「`personas` だけ列名が違う
    /// ため一律 `user_id` 決め打ちだと無条件でスキップされる」を再現・回帰防止するため、この不一致を
    /// そのままフィクスチャにも反映している。
    fn source_db() -> Connection {
        let conn = Connection::open_in_memory().expect("mem db");
        conn.execute_batch(
            "CREATE TABLE users (id TEXT PRIMARY KEY, username TEXT);\
             CREATE TABLE todos (id INTEGER PRIMARY KEY, user_id TEXT, title TEXT);\
             CREATE TABLE message_logs (id INTEGER PRIMARY KEY, user_id TEXT, content TEXT);\
             CREATE TABLE personas (id INTEGER PRIMARY KEY, owner_id TEXT, name TEXT);\
             CREATE TABLE bots (id TEXT PRIMARY KEY, user_id TEXT, name TEXT);\
             CREATE INDEX idx_todos_user ON todos(user_id);\
             CREATE VIRTUAL TABLE message_logs_fts USING fts5(content);",
        )
        .expect("ddl");
        // 2 ユーザー分を入れる。
        conn.execute_batch(
            "INSERT INTO users (id, username) VALUES ('alice','A'),('bob','B');\
             INSERT INTO todos (user_id, title) VALUES ('alice','買い物'),('alice','掃除'),('bob','他人');\
             INSERT INTO message_logs (user_id, content) VALUES ('alice','hi'),('bob','bye');\
             INSERT INTO personas (owner_id, name) VALUES ('alice','秘書'),('bob','執事');\
             INSERT INTO bots (id, user_id, name) VALUES ('b1','alice','MyBot'),('b2','bob','Other');\
             INSERT INTO message_logs_fts (content) VALUES ('hi');",
        )
        .expect("seed");
        conn
    }

    #[test]
    fn export_preserves_tag_provenance_and_opt_out_without_other_users() {
        let src = source_db();
        src.execute_batch(r#"ALTER TABLE todos ADD COLUMN bot_id TEXT;
            CREATE TABLE todo_tagging (todo_id INTEGER PRIMARY KEY, explicit_tags TEXT, auto_tags TEXT, disabled INTEGER);
            INSERT INTO todo_tagging VALUES (1,'["manual"]','["auto"]',0), (2,'[]','[]',1), (3,'["secret"]','[]',0);"#).unwrap();
        let dest = Connection::open_in_memory().unwrap();
        export_user_data(&src, &dest, "alice").unwrap();
        let rows: Vec<(i64, String, String, i64)> = dest
            .prepare("SELECT * FROM todo_tagging ORDER BY todo_id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            vec![
                (1, r#"["manual"]"#.into(), r#"["auto"]"#.into(), 0),
                (2, "[]".into(), "[]".into(), 1)
            ]
        );
    }
    #[test]
    fn export_copies_only_target_user_rows() {
        let src = source_db();
        let dest = Connection::open_in_memory().expect("dest");
        export_user_data(&src, &dest, "alice").expect("export");

        // users: 本人のみ。
        let users: i64 = dest
            .query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
            .unwrap();
        assert_eq!(users, 1);
        let name: String = dest
            .query_row("SELECT username FROM users", [], |r| r.get(0))
            .unwrap();
        assert_eq!(name, "A");

        // todos: alice の 2 件のみ（bob は除外）。
        let todos: i64 = dest
            .query_row("SELECT COUNT(*) FROM todos", [], |r| r.get(0))
            .unwrap();
        assert_eq!(todos, 2);

        // message_logs: alice の 1 件のみ。
        let logs: i64 = dest
            .query_row("SELECT COUNT(*) FROM message_logs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(logs, 1);

        // bots: alice がオーナーの 1 件のみ。
        let bots: i64 = dest
            .query_row("SELECT COUNT(*) FROM bots", [], |r| r.get(0))
            .unwrap();
        assert_eq!(bots, 1);

        // personas: owner_id で alice の 1 件のみ（#50 の調査で発覚した別バグの回帰確認）。
        let personas: i64 = dest
            .query_row("SELECT COUNT(*) FROM personas", [], |r| r.get(0))
            .unwrap();
        assert_eq!(personas, 1);
        let persona_name: String = dest
            .query_row("SELECT name FROM personas", [], |r| r.get(0))
            .unwrap();
        assert_eq!(persona_name, "秘書");
    }

    #[test]
    fn export_includes_personas_scoped_by_owner_id() {
        // #50 の FK 修正を調査中に発覚した別バグ: USER_SCOPED_TABLES が一律 `user_id` 決め打ちだと
        // 実スキーマで `owner_id` 列の `personas` は `prepare` が「no such column: user_id」で失敗し、
        // テーブル不在と同じ skip 経路に巻き込まれて常に無条件でスキップされていた（エラーにならず
        // 静かに 0 件）。`USER_SCOPED_TABLES` に `personas` 専用の絞り込み列（`owner_id`）を持たせた
        // ことで正しくコピーされることを検証する。
        let src = source_db();
        let dest = Connection::open_in_memory().expect("dest");
        export_user_data(&src, &dest, "alice").expect("export");

        let names: Vec<String> = {
            let mut stmt = dest
                .prepare("SELECT name FROM personas ORDER BY id")
                .unwrap();
            stmt.query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap()
        };
        // alice のペルソナのみ（bob の「執事」は含まれない）。
        assert_eq!(names, vec!["秘書".to_owned()]);
    }

    #[test]
    fn copy_rows_propagates_non_missing_table_errors() {
        // テーブルは存在するが絞り込み列が無い（列名の取り違え等）場合は、テーブル不在の skip と
        // 区別して呼び出し側へエラーを伝播させる（#50 の調査で発覚した「エラーにもならず静かに
        // データが欠落する」問題の再発防止）。
        let src = source_db();
        let dest = Connection::open_in_memory().expect("dest");
        // personas の実列は owner_id。存在しない列名を渡すと「no such column」で失敗するはずで、
        // これは「no such table」ではないため Ok(()) へ握り潰されてはならない。
        let err = copy_rows(&src, &dest, "personas", "nonexistent_column", "alice")
            .expect_err("column mismatch must propagate, not be swallowed");
        assert!(
            !is_missing_table(&err),
            "must not be classified as missing table"
        );
    }

    #[test]
    fn export_excludes_fts_shadow_tables() {
        let src = source_db();
        let dest = Connection::open_in_memory().expect("dest");
        export_user_data(&src, &dest, "alice").expect("export");
        // message_logs_fts のスキーマはコピーされない（NOT LIKE 'message_logs_fts%'）。
        let has_fts: i64 = dest
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'message_logs_fts%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(has_fts, 0);
    }

    /// FK 付きスキーマ（issue #50 が報告した失敗クラスの最小再現）を持つソース DB を作る。
    ///
    /// `export_user_data` は `users` → ユーザースコープの各テーブル → `bots` の順でコピーするため、
    /// `bots(id)` を参照する行は親（`bots`）より先に INSERT される。`bot_active_personas` は実際の
    /// migrations（`crates/yuuka-db/migrations/V17__baseline.sql`）にある実テーブル名を借りるが、
    /// ここでの `bot_id → bots(id)` FK は本番スキーマの厳密な複製ではなく、「`bots` より先にコピー
    /// される表が `bots(id)` を参照する」という issue #50 の依存関係の形を再現するためのもの。
    /// `rusqlite` の `bundled` feature は `-DSQLITE_DEFAULT_FOREIGN_KEYS=1` でビルドされるため、
    /// 送り先 DB（新規接続）でも既定で外部キー制約が有効になり、この順序で INSERT すると
    /// `FOREIGN KEY constraint failed` になる（本番で実際に発生した障害）。
    fn source_db_with_foreign_keys() -> Connection {
        let conn = Connection::open_in_memory().expect("mem db");
        conn.execute_batch(
            "CREATE TABLE users (id TEXT PRIMARY KEY, username TEXT NOT NULL);\
             CREATE TABLE bots (id TEXT PRIMARY KEY, user_id TEXT NOT NULL, name TEXT NOT NULL,\
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE);\
             CREATE TABLE bot_active_personas (user_id TEXT NOT NULL, bot_id TEXT NOT NULL,\
                PRIMARY KEY (user_id, bot_id),\
                FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,\
                FOREIGN KEY (bot_id) REFERENCES bots(id) ON DELETE CASCADE);",
        )
        .expect("ddl");
        conn.execute_batch(
            "INSERT INTO users (id, username) VALUES ('alice','A');\
             INSERT INTO bots (id, user_id, name) VALUES ('b1','alice','MyBot');\
             INSERT INTO bot_active_personas (user_id, bot_id) VALUES ('alice','b1');",
        )
        .expect("seed");
        conn
    }

    #[test]
    fn export_survives_foreign_keys_when_parent_copied_later() {
        // #50: dest は新規接続のため FK 既定 ON（bundled の -DSQLITE_DEFAULT_FOREIGN_KEYS=1）。
        // bots が最後にコピーされる現行の並びでも失敗せず、両テーブルの行が両方とも
        // コピーされる（FK を切っても対象データが欠落しない）ことを検証する。
        let src = source_db_with_foreign_keys();
        let dest = Connection::open_in_memory().expect("dest");
        export_user_data(&src, &dest, "alice").expect("export must survive FK-ordered copy");

        let bots: i64 = dest
            .query_row("SELECT COUNT(*) FROM bots", [], |r| r.get(0))
            .unwrap();
        assert_eq!(bots, 1);
        let links: i64 = dest
            .query_row("SELECT COUNT(*) FROM bot_active_personas", [], |r| r.get(0))
            .unwrap();
        assert_eq!(links, 1);
    }

    #[test]
    fn copy_rows_skips_missing_table() {
        let src = source_db();
        let dest = Connection::open_in_memory().expect("dest");
        // 送り先に存在しないテーブル名でも prepare 失敗 → skip（Node try/catch）でエラーにしない。
        copy_rows(&src, &dest, "nonexistent_table", "user_id", "alice").expect("skip missing");
    }

    #[test]
    fn export_preserves_column_order() {
        // dest スキーマは src と同一定義でコピーされるため列順が保たれ、値が正しい列へ入る。
        let src = source_db();
        let dest = Connection::open_in_memory().expect("dest");
        export_user_data(&src, &dest, "alice").expect("export");
        let titles: Vec<String> = {
            let mut stmt = dest.prepare("SELECT title FROM todos ORDER BY id").unwrap();
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            rows
        };
        assert_eq!(titles, vec!["買い物".to_owned(), "掃除".to_owned()]);
    }

    #[test]
    fn backup_file_name_format() {
        let dt = jiff::civil::date(2026, 6, 12).at(4, 30, 5, 0);
        assert_eq!(
            backup_file_name("bot_1", dt),
            "yuuka_backup_bot_1_20260612_043005.yuuka"
        );
    }

    #[test]
    fn backup_file_name_always_has_prefix_and_ext() {
        let now = jiff::ZonedDateTime::now().datetime();
        let name = backup_file_name("b", now);
        assert!(name.starts_with(BACKUP_PREFIX));
        assert!(name.starts_with(&bot_backup_prefix("b")));
        assert!(name.ends_with(".yuuka"));
        // yuuka_backup_ (13) + b_ (2) + 8 + _ (1) + 6 + .yuuka (6) = 36。
        assert_eq!(name.len(), 36);
    }

    #[test]
    fn zip_single_file_roundtrips() {
        let payload = b"hello sqlite bytes";
        let zipped = zip_single_file("data/yuuka.db", payload).expect("zip");
        // ZIP マジック（PK\x03\x04）。
        assert_eq!(&zipped[0..2], b"PK");
        // 読み戻して内容とエントリ名を検証。
        let reader = std::io::Cursor::new(zipped);
        let mut archive = zip::ZipArchive::new(reader).expect("open zip");
        assert_eq!(archive.len(), 1);
        let mut file = archive.by_index(0).expect("entry");
        assert_eq!(file.name().unwrap(), "data/yuuka.db");
        use std::io::Read as _;
        let mut out = Vec::new();
        file.read_to_end(&mut out).expect("read");
        assert_eq!(out, payload);
    }

    #[test]
    fn retry_waits_grow_and_then_stay_at_a_day() {
        let waits: Vec<i64> = (0..6).map(retry_hours).collect();
        assert_eq!(waits, [1, 3, 8, 24, 24, 24]);
    }

    #[test]
    fn one_backup_per_user_at_a_time() {
        let users = Arc::new(Mutex::new(HashSet::new()));
        let first = Running::start(&users, "u");
        assert!(first.is_some());
        assert!(Running::start(&users, "u").is_none());
        assert!(Running::start(&users, "other").is_some());
        drop(first);
        assert!(Running::start(&users, "u").is_some());
    }

    /// 失敗は Bot ごとに記録し、そろうまで利用者の最終実行の時刻は変わらない。
    #[tokio::test]
    async fn results_are_recorded_per_bot() {
        let test_db = TestDb::migrated();
        test_db.exec(
            "INSERT INTO users (id, username, salt, backup_last_run_at) \
               VALUES ('u', 'U', 'x', '2026-07-01 00:15:00'); \
             INSERT INTO bots (id, user_id, name) VALUES ('a', 'u', 'A'), ('b', 'u', 'B');",
        );
        let db = test_db.db();
        let state = |bot: &str| -> (Option<String>, i64, Option<String>) {
            test_db
                .conn()
                .query_row(
                    "SELECT last_run_at, failures, retry_at FROM bot_backup_state WHERE bot_id = ?1",
                    [bot],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap()
        };
        let last_run = || -> String {
            test_db
                .conn()
                .query_row("SELECT backup_last_run_at FROM users", [], |r| r.get(0))
                .unwrap()
        };
        let at = |hour: i8| {
            jiff::civil::date(2026, 7, 2)
                .at(hour, 15, 0, 0)
                .to_zoned_datetime(jiff::tz::TimeZone::system())
                .unwrap()
        };

        record_result(&db, "a", true, &at(0)).await.unwrap();
        record_result(&db, "b", false, &at(0)).await.unwrap();
        touch_backup_last_run(&db, "u", &at(0)).await.unwrap();
        assert_eq!(
            state("a"),
            (Some("2026-07-02 00:15:00".to_owned()), 0, None)
        );
        assert_eq!(
            state("b"),
            (None, 1, Some("2026-07-02 01:15:00".to_owned()))
        );
        assert_eq!(last_run(), "2026-07-01 00:15:00", "B が送れていない");

        record_result(&db, "b", false, &at(1)).await.unwrap();
        assert_eq!(
            state("b"),
            (None, 2, Some("2026-07-02 04:15:00".to_owned()))
        );

        record_result(&db, "b", true, &at(4)).await.unwrap();
        touch_backup_last_run(&db, "u", &at(4)).await.unwrap();
        assert_eq!(
            state("b"),
            (Some("2026-07-02 04:15:00".to_owned()), 0, None)
        );
        assert_eq!(last_run(), "2026-07-02 04:15:00");
    }

    #[tokio::test]
    async fn timeline_export_contains_db_and_legacy_bytes_from_only_exported_records() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("source.db");
        Connection::open(&path).unwrap();
        let db = yuuka_web::Db::open(&path).unwrap();
        db.writer.transaction(|tx| {
            tx.execute_batch("INSERT INTO users(id,username,salt) VALUES('u','U','x'),('other','O','x');
                INSERT INTO bots(id,user_id,name) VALUES('b','u','B'),('foreign','other','F');
                INSERT INTO timeline_records(id,user_id,bot_id,date,type,media_path,media_type) VALUES
                (1,'u','b','2026-10-20','media','current.png','photo'),
                (2,'u','b','2026-10-20','media','legacy.png','photo'),
                (3,'other','foreign','2026-10-20','media','private.png','photo');
                INSERT INTO timeline_media_assets(record_id,user_id,bot_id,filename,mime_type,bytes) VALUES
                (1,'u','b','current.png','image/png',x'010203'),
                (3,'other','foreign','private.png','image/png',x'999999');").map_err(yuuka_db::map_sqlite)?;
            Ok(())
        }).await.unwrap();
        std::fs::write(temp.path().join("legacy.png"), [4, 5, 6]).unwrap();
        let bytes = super::export_user_database_with_media_dir(&db, "u", temp.path())
            .await
            .unwrap();
        let media = super::exported_timeline_media(&bytes).unwrap();
        assert_eq!(
            media,
            vec![
                ("current.png".to_owned(), vec![1, 2, 3]),
                ("legacy.png".to_owned(), vec![4, 5, 6])
            ]
        );
        // The export is self-contained: the legacy original is no longer needed to read it.
        std::fs::remove_file(temp.path().join("legacy.png")).unwrap();
        assert_eq!(super::exported_timeline_media(&bytes).unwrap(), media);
        assert!(
            super::export_user_database_with_media_dir(&db, "u", temp.path())
                .await
                .is_err(),
            "missing referenced bytes cannot be reported as a successful complete backup"
        );
    }
}
