//! `McpProvider`（§4.4）— 各ユーザーの登録済み + 有効な MCP サーバーのツールを Gemini FC ループへ
//! 動的登録する [`ToolProvider`]。Node `src/functions/mcpDynamic.ts` パリティ。
//!
//! **構築は非同期・使用は同期**: [`ToolProvider::list`] は同期契約だが、MCP のツール探索は DB 読み取り +
//! ネットワーク（`tools/list`）を要する。そこで会話 1 ターンの開始前に [`McpProvider::discover`] で
//! サーバー解決 → キャッシュ鮮度確認（TTL 1 時間）→ 動的ツール名の生成 → 宣言と dispatch 表の materialize
//! を済ませ、[`ToolProvider::list`] は生成済み宣言を（露出ゲート越しに）返すだけにする。Node が FC ループ
//! 前に `getMcpFunctionModuleForBot` で FunctionModule を組むのと同じ分業。
//!
//! **ターンで外部サーバーを待たない**（issue #331 項目 1）: TTL を過ぎたキャッシュはそのまま使い、
//! `tools/list` の再取得は `tokio::spawn` で裏に回す（stale-while-revalidate。結果は次のターンから使う）。
//! 同じサーバーの再取得は同時に 1 本だけにし、失敗したサーバーは [`TOOLS_REFRESH_FAILURE_BACKOFF`] の間
//! 再試行しない（[`ToolsRefreshState`]）。一度も取得できていないサーバーだけはその場で取りに行くが、
//! サーバー間は並行で、ターンが待つのは全体で [`INITIAL_TOOLS_FETCH_WAIT`] まで（間に合わなければ
//! 取得は裏で続け、次のターンから使う）。
//!
//! **スコープ規約**: Bot へ許可されたサーバー + システムレベル登録（[`repo::list_servers_granted_to_bot`]）。
//! 呼び出し時の再検証も同一スコープ。システムデフォルト Bot（`system_default`）は案内役でツールを
//! 使わないため、常に空 provider にする（issue #143）。
//!
//! **露出ゲート**: MCP 動的ツールは秘書ツール（Node は `caps.has("mcp")` 経路のみ・秘書経路）。
//! [`ToolExposure`] を `mcp` 能力 + 秘書経路で構成し、`list` で `is_visible(ctx)` を通す。
//!
//! **live 検証は実環境へ延期**: 実 MCP サーバーへの `tools/list`/`tools/call` HTTP はネットワークを要する
//! ためユニットテスト対象外（[`crate::RmcpClient`] 同様）。ユニットテストは純ロジック（動的ツール名の
//! 生成/衝突退避、fake `McpClient` からの `list` 組み立て、`invoke` の dispatch 経路と `tools/call` 形状、
//! キャッシュ TTL・再取得の重複抑止とバックオフ、露出ゲート）に限定する。

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{json, Value};
use yuuka_core::tool::{FunctionDeclaration, ToolExposure};
use yuuka_core::{BotId, ToolContext, ToolError, ToolName, ToolOutcome, ToolProvider};
use yuuka_web::Db;

use crate::repo::{self, McpServerRecord};
use crate::{McpClient, McpTool};

/// Gemini Function 名の最大長（Node `MAX_FUNCTION_NAME_LENGTH` = 63・英数字/`_`・64 文字未満）。
const MAX_FUNCTION_NAME_LENGTH: usize = 63;

/// ツールキャッシュの TTL（Node `TOOLS_CACHE_TTL_MS` = 1 時間ごとに再取得・§4.4.2）。
pub const TOOLS_CACHE_TTL: Duration = Duration::from_secs(60 * 60);

/// ツール一覧の再取得に失敗したサーバーを、次に試すまで空ける時間（issue #331 項目 1）。
///
/// 応答しないサーバーへ毎ターン接続を試みて、そのたびにタイムアウトまで待つことを避ける。
pub const TOOLS_REFRESH_FAILURE_BACKOFF: Duration = Duration::from_secs(5 * 60);

/// 一度も取得できていないサーバーの `tools/list` を、ターンの中で待つ上限（全サーバー合計）。
pub const INITIAL_TOOLS_FETCH_WAIT: Duration = Duration::from_secs(5);

/// 名前空間接頭辞（Node `mcp{serverId}_...`）。ここでは接頭辞だけを定数化し名前生成は関数で行う。
const MCP_PREFIX: &str = "mcp";

/// MCP ツールの Gemini Function 名を生成する（Node `mcpFunctionName`）。
///
/// `mcp{serverId}_{sanitized}` を 63 文字へ切り詰める。`sanitized` は `[^a-zA-Z0-9_]` を `_` へ置換。
#[must_use]
pub fn mcp_function_name(server_id: i64, tool_name: &str) -> String {
    let sanitized: String = tool_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let name = format!("{MCP_PREFIX}{server_id}_{sanitized}");
    truncate_chars(&name, MAX_FUNCTION_NAME_LENGTH)
}

/// 名前衝突時に決定的な短ハッシュを付与して 63 文字以内で一意化する（Node `disambiguateFunctionName`）。
///
/// サニタイズ（`list-items` と `list.items` → `mcp1_list_items`）や 63 字切り詰めで別ツールが同名になり、
/// 2 番目が無言で捨てられる事故を防ぐ。ハッシュは `sha1(serverId:toolName)` の先頭 6 桁 hex。
fn disambiguate_function_name(server_id: i64, tool_name: &str, used: &HashSet<String>) -> String {
    let base = mcp_function_name(server_id, tool_name);
    let hash = short_hash(server_id, tool_name);
    // base を (63 - (hash+1)) 文字へ切り詰め + `_{hash}`（Node と同じ組み立て）。
    let head_len = MAX_FUNCTION_NAME_LENGTH.saturating_sub(hash.len() + 1);
    let mut candidate = format!("{}_{hash}", truncate_chars(&base, head_len));
    let mut n = 0u32;
    while used.contains(&candidate) {
        let tag = format!("_{hash}_{n}");
        let head_len = MAX_FUNCTION_NAME_LENGTH.saturating_sub(tag.len());
        candidate = format!("{}{tag}", truncate_chars(&base, head_len));
        n += 1;
    }
    candidate
}

/// 文字数（char 単位・Node `slice` パリティ）で切り詰める。
fn truncate_chars(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

/// `sha1(serverId:toolName)` の先頭 6 桁 hex（Node `createHash("sha1")...digest("hex").slice(0,6)`）。
fn short_hash(server_id: i64, tool_name: &str) -> String {
    use sha1::{Digest, Sha1};
    let digest = Sha1::digest(format!("{server_id}:{tool_name}").as_bytes());
    // hex 文字列の先頭 6 桁（= 3 バイト分）。
    let hex = hex::encode(digest);
    truncate_chars(&hex, 6)
}

/// dispatch 表の 1 エントリ（Function 名 → 所有サーバー + ツール名）。
#[derive(Debug, Clone)]
struct DispatchEntry {
    /// 所有サーバー ID（再検証・監査 detail に使う）。
    server_id: i64,
    /// 上流ツール名（`tools/call` の `name`）。
    tool_name: String,
    /// 表示名（監査 target・成功応答の `server`）。
    server_name: String,
}

/// 各ユーザーの MCP サーバー群から動的登録した provider。会話 1 ターンごとに [`Self::discover`] で作る。
pub struct McpProvider {
    /// 生成済みの動的ツール宣言（露出ゲートは [`ToolProvider::list`] で適用）。
    declarations: Vec<FunctionDeclaration>,
    /// Function 名 → dispatch エントリ（`invoke` の解決表）。
    dispatch: HashMap<ToolName, DispatchEntry>,
    /// 露出分類（MCP 動的ツール = `mcp` 能力 + 秘書経路・全ツール共通）。
    exposure: ToolExposure,
    /// `tools/call` 発行に使う外部 MCP クライアント。
    client: Arc<dyn McpClient>,
    /// 呼び出し時の可用性再検証（`invoke` で許可・有効の再チェック）に使う DB。
    db: Db,
    /// この provider を組んだ Bot ID（再検証スコープの鍵）。
    bot_id: String,
}

impl McpProvider {
    /// MCP 動的ツールの露出分類（`mcp` 能力・秘書経路のみ・guild スコープ非依存）。
    #[must_use]
    fn mcp_exposure() -> ToolExposure {
        ToolExposure {
            capability: Some("mcp"),
            secretary: true,
            guild_assistant: false,
            requires_guild: false,
        }
    }

    /// 会話 1 ターンの MCP 動的ツールを探索して provider を構築する（Node `getMcpFunctionModuleForBot`）。
    ///
    /// 手順: (1) Bot へ許可されたサーバーを解決 → enabled 絞り込み。(2) 各サーバーのツール定義を
    /// 集める（[`Self::collect_tools`]。古いキャッシュは裏で再取得し、このターンは既存キャッシュを使う）。
    /// (3) 各ツールを `mcp{id}_{name}` へ命名（衝突は退避名で一意化）し宣言 + dispatch 表を組む。
    /// サーバー取得自体が失敗しても空 provider を返す（FC ループを落とさない・Node の try/catch パリティ）。
    ///
    /// `bot_id == "system_default"`（案内役）は探索せず空 provider を返す。
    pub async fn discover(db: Db, client: Arc<dyn McpClient>, bot_id: &str) -> Self {
        Self::discover_with_wait(db, client, bot_id, INITIAL_TOOLS_FETCH_WAIT).await
    }

    /// [`Self::discover`] の本体。`initial_wait` は未取得サーバーの `tools/list` を待つ上限（テストで短くする）。
    async fn discover_with_wait(
        db: Db,
        client: Arc<dyn McpClient>,
        bot_id: &str,
        initial_wait: Duration,
    ) -> Self {
        if bot_id == BotId::SYSTEM_DEFAULT {
            return Self::empty(db, client, bot_id);
        }

        // (1) サーバー解決（失敗は空 provider・Node catch）。
        let servers = match Self::resolve_servers(&db, bot_id).await {
            Ok(s) => s,
            Err(e) => {
                tracing::error!(bot = %bot_id, error = %e, "MCP サーバー一覧の取得に失敗（動的ツールをスキップ）");
                return Self::empty(db, client, bot_id);
            }
        };

        // (2) ツール定義（サーバーの並び順のまま）。
        let tool_sets = Self::collect_tools(&db, &client, &servers, initial_wait).await;

        let mut declarations = Vec::new();
        let mut dispatch = HashMap::new();
        let mut used_names: HashSet<String> = HashSet::new();

        for (server, tools) in servers.iter().zip(tool_sets) {
            for tool in tools {
                // 画面専用（`_meta.ui.visibility` に "model" が無い）ツールは AI に見せない（MCP Apps の MUST）。
                if tool.name.is_empty() || !tool.visible_to_model() {
                    continue;
                }
                // (3) Function 名（衝突は退避名で一意化・Node buildMcpFunctionModule）。
                let base = mcp_function_name(server.id, &tool.name);
                let fn_name = if used_names.contains(&base) {
                    let disambiguated =
                        disambiguate_function_name(server.id, &tool.name, &used_names);
                    tracing::warn!(
                        server = %server.name,
                        base = %base,
                        renamed = %disambiguated,
                        tool = %tool.name,
                        "MCP Function 名が衝突したため退避名へ一意化"
                    );
                    disambiguated
                } else {
                    base
                };
                used_names.insert(fn_name.clone());

                // ToolName は namespace 付き（`mcp:{fn_name}`）で型保証する。fn_name は既に英数字/`_` のみ。
                let Ok(name) = ToolName::namespaced(MCP_PREFIX, &fn_name) else {
                    continue;
                };

                let description = build_description(server, tool.description.as_deref());
                declarations.push(FunctionDeclaration {
                    name: name.clone(),
                    description,
                    parameters_json_schema: normalize_schema(tool.input_schema),
                    // 確認要求はサーバー単位（`requires_confirmation`）。FC ループ側で承認導線を出す。
                    requires_confirmation: server.requires_confirmation == 1,
                });
                dispatch.insert(
                    name,
                    DispatchEntry {
                        server_id: server.id,
                        tool_name: tool.name,
                        server_name: server.name.clone(),
                    },
                );
            }
        }

        Self {
            declarations,
            dispatch,
            exposure: Self::mcp_exposure(),
            client,
            db,
            bot_id: bot_id.to_owned(),
        }
    }

    /// 応答待ち表示用のツール名（Function 名 → `mcp:{サーバー名}_{ツール名}`）。
    ///
    /// Function 名（`mcp:mcp{id}_...`）はサーバー ID しか含まず利用者には読めないため、PWA / Android の
    /// 「`notion_search` を呼び出し中...」表示では利用者が付けたサーバー名と上流ツール名に置き換える。
    /// 名前空間（`mcp:`）は残し、表示側が組み込みツールと同じく先頭の名前空間だけを落とす。
    #[must_use]
    pub fn activity_labels(&self) -> HashMap<String, String> {
        self.dispatch
            .iter()
            .map(|(name, entry)| {
                (
                    name.as_str().to_owned(),
                    format!("{MCP_PREFIX}:{}_{}", entry.server_name, entry.tool_name),
                )
            })
            .collect()
    }

    /// 空 provider（サーバー未解決・取得失敗時）。
    fn empty(db: Db, client: Arc<dyn McpClient>, bot_id: &str) -> Self {
        Self {
            declarations: Vec::new(),
            dispatch: HashMap::new(),
            exposure: Self::mcp_exposure(),
            client,
            db,
            bot_id: bot_id.to_owned(),
        }
    }

    /// Bot へ許可されたサーバー一覧を解決し enabled のみへ絞る（Node の filter(enabled===1)）。
    async fn resolve_servers(
        db: &Db,
        bot_id: &str,
    ) -> Result<Vec<McpServerRecord>, yuuka_core::DbError> {
        let servers = repo::list_servers_granted_to_bot(db, bot_id).await?;
        Ok(servers.into_iter().filter(|s| s.enabled == 1).collect())
    }

    /// 各サーバーのツール定義を、`servers` と同じ順で集める（Node `ensureFreshToolsCache` の置き換え）。
    ///
    /// - キャッシュが新しい: そのまま使う。
    /// - TTL を過ぎている: 既存キャッシュを使い、再取得は裏に回す（このターンは待たない）。
    /// - 一度も取得できていない: その場で取りに行く。サーバー間は並行で、待つのは全体で `initial_wait`
    ///   まで。間に合わない・失敗したサーバーは既存キャッシュ（通常は空）で続ける。
    ///
    /// どの場合も、同じサーバーの再取得が既に動いているときと、直近に失敗してバックオフ中のときは
    /// 新しく取りに行かない（[`ToolsRefreshState`]）。
    async fn collect_tools(
        db: &Db,
        client: &Arc<dyn McpClient>,
        servers: &[McpServerRecord],
        initial_wait: Duration,
    ) -> Vec<Vec<McpTool>> {
        // 状態を持たないクライアント（未配線・テスト用）では、このターン限りの状態で済ませる。
        let state = client.tools_refresh_state().unwrap_or_default();
        let now_secs = now_unix_secs();
        let deadline = tokio::time::Instant::now() + initial_wait;

        // 先に全サーバーの取得を起こしてから待つ（未取得のサーバー同士を並行にする）。
        let pending: Vec<Option<RefreshHandle>> = servers
            .iter()
            .map(|server| {
                match cache_freshness(server.tools_cache_updated.as_deref(), now_secs) {
                    CacheFreshness::Fresh => None,
                    CacheFreshness::Stale => {
                        // JoinHandle を捨てても取得は続く。結果は DB に保存され、次のターンから使う。
                        drop(start_refresh(db, client, server, &state));
                        None
                    }
                    CacheFreshness::Missing => start_refresh(db, client, server, &state),
                }
            })
            .collect();

        let mut tool_sets = Vec::with_capacity(servers.len());
        for (server, handle) in servers.iter().zip(pending) {
            let fetched = match handle {
                Some(handle) => match tokio::time::timeout_at(deadline, handle).await {
                    Ok(Ok(tools)) => tools,
                    Ok(Err(e)) => {
                        tracing::warn!(server = %server.name, error = %e, "MCP Tool の取得タスクが異常終了");
                        None
                    }
                    Err(_) => {
                        tracing::info!(
                            server = %server.name,
                            "MCP Tool の初回取得が待ち時間内に終わらなかった（取得は裏で続け、次のターンから使う）"
                        );
                        None
                    }
                },
                None => None,
            };
            // 取得できなかった（または取りに行かなかった）サーバーは既存キャッシュを完全パース。
            tool_sets.push(fetched.unwrap_or_else(|| repo::parse_tools_cache_full(server)));
        }
        tool_sets
    }
}

/// 裏で動かす `tools/list` 再取得タスク（成功ならツール定義・失敗は `None`）。
type RefreshHandle = tokio::task::JoinHandle<Option<Vec<McpTool>>>;

/// `tools/list` の再取得をタスクとして起こす。成功したら tools_cache を更新する。
///
/// 同じサーバーの再取得が動いている・バックオフ中なら何もせず `None`。
fn start_refresh(
    db: &Db,
    client: &Arc<dyn McpClient>,
    server: &McpServerRecord,
    state: &Arc<ToolsRefreshState>,
) -> Option<RefreshHandle> {
    let Some(ticket) = RefreshTicket::acquire(state, server.id, Instant::now()) else {
        tracing::debug!(
            server = %server.name,
            "MCP Tool の再取得は実行中かバックオフ中のため見送り"
        );
        return None;
    };
    let db = db.clone();
    let client = Arc::clone(client);
    let server = server.clone();
    Some(tokio::spawn(async move {
        match client.refresh_tools(&server).await {
            Ok(tools) => {
                // キャッシュを永続化（inputSchema 込み）。保存に失敗すると次も古いままなので失敗扱いにする
                // （毎ターン取り直さないように）。
                let json_str = tools_to_cache_json(&tools);
                let saved = match repo::update_tools_cache(&db, server.id, &json_str).await {
                    Ok(()) => true,
                    Err(e) => {
                        tracing::warn!(server = %server.name, error = %e, "MCP tools_cache の更新に失敗");
                        false
                    }
                };
                ticket.finish(saved);
                Some(tools)
            }
            Err(e) => {
                tracing::warn!(
                    server = %server.name,
                    error = %e,
                    "MCP Tool キャッシュの更新に失敗（既存キャッシュで続行・しばらく再試行しない）"
                );
                ticket.finish(false);
                None
            }
        }
    }))
}

/// ツール一覧の再取得の状態（サーバーごとの実行中・直近の失敗時刻）。issue #331 項目 1。
///
/// プロセスで 1 つ（[`crate::RmcpClient`] が持つ）を全ターンで共有し、同じサーバーの再取得を同時に
/// 1 本へまとめ、失敗したサーバーは [`TOOLS_REFRESH_FAILURE_BACKOFF`] の間取りに行かない。
#[derive(Debug, Default)]
pub struct ToolsRefreshState {
    book: Mutex<RefreshBook>,
}

#[derive(Debug, Default)]
struct RefreshBook {
    /// 再取得が動いているサーバー。
    in_flight: HashSet<i64>,
    /// 直近の再取得が失敗したサーバーと、その時刻（成功したら消す）。
    failed_at: HashMap<i64, Instant>,
}

impl ToolsRefreshState {
    fn book(&self) -> MutexGuard<'_, RefreshBook> {
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 再取得を始めてよければ実行中として記録して `true`。実行中・バックオフ中なら `false`。
    fn try_begin(&self, server_id: i64, now: Instant) -> bool {
        let mut book = self.book();
        if book.in_flight.contains(&server_id) {
            return false;
        }
        if let Some(failed_at) = book.failed_at.get(&server_id) {
            if now.saturating_duration_since(*failed_at) < TOOLS_REFRESH_FAILURE_BACKOFF {
                return false;
            }
        }
        book.in_flight.insert(server_id);
        true
    }

    /// 再取得を終えたときに呼ぶ。失敗なら `now` からバックオフを始め、成功ならバックオフを解く。
    fn finish(&self, server_id: i64, ok: bool, now: Instant) {
        let mut book = self.book();
        book.in_flight.remove(&server_id);
        if ok {
            book.failed_at.remove(&server_id);
        } else {
            book.failed_at.insert(server_id, now);
        }
    }

    /// サーバーの設定（認証情報など）が変わったときに、バックオフを解いて次のターンで取り直せるようにする。
    pub fn forget(&self, server_id: i64) {
        self.book().failed_at.remove(&server_id);
    }
}

/// 実行中の再取得 1 本分の札。[`Self::finish`] せずに捨てられた（タスクの panic・取り消し）ときも
/// 実行中の記録を残さず、失敗として扱う。
struct RefreshTicket {
    state: Arc<ToolsRefreshState>,
    server_id: i64,
    finished: bool,
}

impl RefreshTicket {
    /// 再取得を始めてよければ札を返す（[`ToolsRefreshState::try_begin`]）。
    fn acquire(state: &Arc<ToolsRefreshState>, server_id: i64, now: Instant) -> Option<Self> {
        state.try_begin(server_id, now).then(|| Self {
            state: Arc::clone(state),
            server_id,
            finished: false,
        })
    }

    /// 結果を記録して札を返す。
    fn finish(mut self, ok: bool) {
        self.finished = true;
        self.state.finish(self.server_id, ok, Instant::now());
    }
}

impl Drop for RefreshTicket {
    fn drop(&mut self) {
        if !self.finished {
            self.state.finish(self.server_id, false, Instant::now());
        }
    }
}

/// `refresh_tools` の結果を tools_cache 用 JSON（`{name, description?, inputSchema?}[]`）へ整形する。
/// routes.rs の `tools_to_cache_json` と同形（Node `updateToolsCache` パリティ）。
pub(crate) fn tools_to_cache_json(tools: &[McpTool]) -> String {
    let arr: Vec<Value> = tools
        .iter()
        .map(|t| {
            let mut obj = serde_json::Map::new();
            obj.insert("name".to_owned(), json!(t.name));
            if let Some(d) = &t.description {
                obj.insert("description".to_owned(), json!(d));
            }
            if let Some(schema) = &t.input_schema {
                obj.insert("inputSchema".to_owned(), schema.clone());
            }
            // MCP Apps の `_meta.ui`（画面の URI と公開先）。ツール定義と同じ形で持つ。
            if let Some(ui) = &t.ui {
                obj.insert("_meta".to_owned(), json!({ "ui": ui }));
            }
            Value::Object(obj)
        })
        .collect();
    serde_json::to_string(&arr).unwrap_or_else(|_| "[]".to_owned())
}

/// ツールキャッシュの鮮度。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CacheFreshness {
    /// TTL 内。そのまま使う。
    Fresh,
    /// TTL 超過（Node の `cacheAge > TOOLS_CACHE_TTL_MS`）。既存キャッシュを使いつつ裏で取り直す。
    Stale,
    /// 一度も取得できていない（null / パース不能）。その場で取りに行く。
    Missing,
}

/// キャッシュの鮮度を判定する。`now_secs` は [`now_unix_secs`] と同じ基準の現在時刻。
///
/// `tools_cache_updated` は `datetime('now','localtime')` 形式（`YYYY-MM-DD HH:MM:SS`・ローカル時刻）。
/// null/パース不能は「未取得」とみなす（Node `Number.isFinite(parsedTs) ? ... : Infinity`）。
fn cache_freshness(updated: Option<&str>, now_secs: i64) -> CacheFreshness {
    match updated.and_then(parse_local_datetime_secs) {
        // now < then（時計巻き戻し等）でも stale 扱いにはしない（差が TTL 未満なら fresh）。
        Some(then) if now_secs.saturating_sub(then) > TOOLS_CACHE_TTL.as_secs() as i64 => {
            CacheFreshness::Stale
        }
        Some(_) => CacheFreshness::Fresh,
        None => CacheFreshness::Missing,
    }
}

/// 現在時刻の Unix 秒（ローカルとの整合のため実時間で比較する）。
fn now_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// `YYYY-MM-DD HH:MM:SS`（ローカル時刻）を Unix 秒へ変換する。
///
/// `tools_cache_updated` は DB がローカルタイムゾーンで書く。TTL 比較には現在時刻もローカル基準で得た
/// Unix 秒を使うため、ここではローカル時刻の壁時計を「そのまま」秒へ換算し、同じローカル基準の now と
/// 引き算する（両者が同一 TZ オフセットのため差分は正しい）。DST 境界の 1 時間ずれは TTL=1h の再取得を
/// 高々 1 回早める/遅らせるだけで実害はない（Node も `Date.parse(local)` で同等の近似）。
fn parse_local_datetime_secs(raw: &str) -> Option<i64> {
    let raw = raw.trim().replace('T', " ");
    let (date, time) = raw.split_once(' ')?;
    let mut d = date.split('-');
    let year: i64 = d.next()?.parse().ok()?;
    let month: i64 = d.next()?.parse().ok()?;
    let day: i64 = d.next()?.parse().ok()?;
    let mut t = time.split(':');
    let hour: i64 = t.next()?.parse().ok()?;
    let min: i64 = t.next()?.parse().ok()?;
    let sec: i64 = t.next().unwrap_or("0").parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // 民間暦 → 通算日数（Howard Hinnant days_from_civil）。ローカル壁時計を「UTC とみなす」秒へ。
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3_600 + min * 60 + sec)
}

/// MCP ツールの宣言 description を組む（Node `[MCP拡張: {name}] {desc} {confirmNote}`・1000 字切り詰め）。
fn build_description(server: &McpServerRecord, tool_description: Option<&str>) -> String {
    let base = tool_description.filter(|s| !s.is_empty()).unwrap_or("");
    let confirm_note = if server.requires_confirmation == 1 {
        "【重要】この外部ツールを実行する前に、必ず「何をするか（ツール名と渡す引数）」をユーザーに見せて、OK（承認）をもらってから呼ぶこと。"
    } else {
        ""
    };
    let text = format!("[MCP拡張: {}] {base} {confirm_note}", server.name);
    truncate_chars(text.trim(), 1000)
}

/// MCP `inputSchema` を FC ループの `parametersJsonSchema`（フル JSON Schema）へ正規化する。
///
/// **Node との差分（意図的）**: Node は `jsonSchemaToGeminiSchema` で旧 `Schema` 型へ変換し、空プロパティの
/// object は `parameters` 自体を省く。Rust コアの [`FunctionDeclaration::parameters_json_schema`] は「フル
/// JSON Schema を `parametersJsonSchema` へ直送」する契約（[`crate::RmcpClient`] 同様に生スキーマを尊重）
/// なので、MCP の `inputSchema` をそのまま載せる（Gemini は JSON Schema を直接受け付ける）。schema 欠落は
/// 空 object（`{"type":"object"}`）へフォールバックする。
fn normalize_schema(input_schema: Option<Value>) -> Value {
    match input_schema {
        Some(v) if v.is_object() => v,
        _ => json!({ "type": "object" }),
    }
}

#[async_trait]
impl ToolProvider for McpProvider {
    fn list(&self, ctx: &ToolContext) -> Vec<FunctionDeclaration> {
        // 露出ゲート（Node `caps.has("mcp")` + 秘書経路）。不可視なら空（宣言も index も作らない）。
        if !self.exposure.is_visible(ctx) {
            return Vec::new();
        }
        self.declarations.clone()
    }

    async fn invoke(
        &self,
        name: &ToolName,
        args: Value,
        ctx: &ToolContext,
    ) -> Result<ToolOutcome, ToolError> {
        // 露出ゲート（能力/経路）: MCP ツールは秘書経路 + mcp 能力でのみ呼べる。
        if !self.exposure.is_visible(ctx) {
            return Err(ToolError::UnknownTool(name.as_str().to_owned()));
        }
        let Some(entry) = self.dispatch.get(name) else {
            return Err(ToolError::UnknownTool(name.as_str().to_owned()));
        };

        // セキュリティ: 呼び出し時点でも可用性を再検証する（無効化/削除・スコープ・§4.4.3）。発話者は ctx.user_id。
        if !self.is_still_available(entry.server_id).await {
            return Ok(ToolOutcome::from_payload(json!({
                "success": false,
                "message": "このMCPサーバーは現在利用できません（無効化または削除されています）。",
            })));
        }

        // 最新レコードを取得（削除/認証情報の変化に追随・Node `getServerById`）。
        let fresh = match repo::get_server_by_id(&self.db, entry.server_id).await {
            Ok(Some(s)) => s,
            Ok(None) => {
                return Ok(ToolOutcome::from_payload(json!({
                    "success": false,
                    "message": "MCPサーバーが見つかりません。",
                })));
            }
            Err(e) => {
                return Ok(ToolOutcome::from_payload(json!({
                    "success": false,
                    "message": format!("MCPツール呼び出しに失敗しました: {e}"),
                })));
            }
        };

        // 監査ログ（actor=発話ユーザー・秘密値は含めない・Node `addAuditLog("mcp.call", ...)`）。
        let detail = json!({
            "botId": ctx.bot_id.as_str(),
            "credentialOwner": fresh.user_id,
        })
        .to_string();
        yuuka_auth::audit::add_audit_log(
            &self.db,
            ctx.user_id.as_str(),
            "mcp.call",
            Some(&format!("{}:{}", entry.server_name, entry.tool_name)),
            Some(&detail),
        )
        .await;

        // tools/call を発行（Node `callTool`）。成功/失敗は Node と同じ `{success, ...}` 形状で返す。
        match self.client.call_tool(&fresh, &entry.tool_name, args).await {
            Ok(result) => Ok(ToolOutcome::from_payload(json!({
                "success": true,
                "server": entry.server_name,
                "tool": entry.tool_name,
                // Node は 30000 文字で切り詰める（過大な結果でトークン枠を潰さない）。
                "result": truncate_chars(&result, 30_000),
            }))),
            Err(msg) => Ok(ToolOutcome::from_payload(json!({
                "success": false,
                "message": format!("MCPツール呼び出しに失敗しました: {msg}"),
            }))),
        }
    }
}

impl McpProvider {
    /// 呼び出し時点の可用性再検証（Node `isStillAvailable` クロージャ）。
    ///
    /// スコープ内の可視サーバーに当該 ID があり、かつ enabled なら true。DB エラーは false（安全側）。
    async fn is_still_available(&self, server_id: i64) -> bool {
        match repo::list_servers_granted_to_bot(&self.db, &self.bot_id).await {
            Ok(list) => list.iter().any(|s| s.id == server_id && s.enabled == 1),
            Err(e) => {
                tracing::warn!(error = %e, "MCP 可用性の再検証に失敗（利用不可扱い）");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── 動的ツール名の生成・衝突退避 ─────────────────────────────────────────────

    #[test]
    fn function_name_basic_and_sanitize() {
        assert_eq!(mcp_function_name(7, "listItems"), "mcp7_listItems");
        // 非 [a-zA-Z0-9_] は `_` へ（`list-items` / `list.items` は同じ形へ潰れる）。
        assert_eq!(mcp_function_name(1, "list-items"), "mcp1_list_items");
        assert_eq!(mcp_function_name(1, "list.items"), "mcp1_list_items");
    }

    #[test]
    fn function_name_truncated_to_63() {
        let long = "a".repeat(200);
        let name = mcp_function_name(1, &long);
        assert_eq!(name.chars().count(), MAX_FUNCTION_NAME_LENGTH);
        assert!(name.starts_with("mcp1_a"));
    }

    #[test]
    fn disambiguate_is_deterministic_and_unique() {
        let mut used = HashSet::new();
        // 衝突源: サニタイズで同名になる 2 ツール。
        let a = mcp_function_name(1, "list-items");
        used.insert(a.clone());
        let b = disambiguate_function_name(1, "list.items", &used);
        assert_ne!(a, b, "退避名は元と異なる");
        assert!(b.chars().count() <= MAX_FUNCTION_NAME_LENGTH);
        // 決定的: 同じ入力・同じ used で同じ結果。
        let b2 = disambiguate_function_name(1, "list.items", &used);
        assert_eq!(b, b2);
        // used に退避名も入れて再度衝突させると別名（_hash_0）になる。
        used.insert(b.clone());
        let c = disambiguate_function_name(1, "list.items", &used);
        assert_ne!(b, c);
        assert!(c.chars().count() <= MAX_FUNCTION_NAME_LENGTH);
    }

    #[test]
    fn short_hash_matches_node_sha1_prefix() {
        // Node: createHash("sha1").update("1:abc").digest("hex").slice(0,6)。
        // sha1("1:abc") = 30d54a1... の先頭 6 桁。決定的・入力で安定。
        let h = short_hash(1, "abc");
        assert_eq!(h.chars().count(), 6);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
        // 同一入力は同一ハッシュ・異なる入力は（ほぼ確実に）別ハッシュ。
        assert_eq!(h, short_hash(1, "abc"));
        assert_ne!(short_hash(1, "abc"), short_hash(2, "abc"));
        assert_ne!(short_hash(1, "abc"), short_hash(1, "abd"));
    }

    // ── スキーマ正規化 ────────────────────────────────────────────────────────

    #[test]
    fn schema_normalization() {
        // object はそのまま。
        let s = json!({ "type": "object", "properties": { "x": { "type": "string" } } });
        assert_eq!(normalize_schema(Some(s.clone())), s);
        // None は空 object。
        assert_eq!(normalize_schema(None), json!({ "type": "object" }));
        // 非 object（配列/文字列）は空 object へフォールバック。
        assert_eq!(
            normalize_schema(Some(json!([1, 2]))),
            json!({ "type": "object" })
        );
        assert_eq!(
            normalize_schema(Some(json!("x"))),
            json!({ "type": "object" })
        );
    }

    // ── description 生成 ─────────────────────────────────────────────────────

    fn rec(id: i64, name: &str, requires_confirmation: i64) -> McpServerRecord {
        McpServerRecord {
            id,
            user_id: Some("alice".to_owned()),
            name: name.to_owned(),
            endpoint_url: "https://mcp.example/mcp".to_owned(),
            auth_credential_encrypted: None,
            auth_credential_iv: None,
            auth_credential_tag: None,
            tools_cache: "[]".to_owned(),
            tools_cache_updated: None,
            requires_confirmation,
            enabled: 1,
            created_at: "now".to_owned(),
        }
    }

    #[test]
    fn description_includes_server_name_and_confirm_note() {
        let d = build_description(&rec(1, "MyMcp", 1), Some("Does things"));
        assert!(d.starts_with("[MCP拡張: MyMcp] Does things"));
        assert!(d.contains("承認")); // requires_confirmation=1 → 確認注記あり。

        // requires_confirmation=0 → 注記なし。description 欠落は空扱い（サーバー名のみ）。
        let d2 = build_description(&rec(2, "NoConfirm", 0), None);
        assert!(d2.starts_with("[MCP拡張: NoConfirm]"));
        assert!(!d2.contains("承認"));
        assert!(d2.chars().count() <= 1000);
    }

    // ── キャッシュ TTL 判定 ───────────────────────────────────────────────────

    #[test]
    fn cache_missing_for_null_and_bad_dates() {
        let now = now_unix_secs();
        assert_eq!(cache_freshness(None, now), CacheFreshness::Missing);
        assert_eq!(
            cache_freshness(Some("not-a-date"), now),
            CacheFreshness::Missing
        );
        assert_eq!(cache_freshness(Some(""), now), CacheFreshness::Missing);
    }

    #[test]
    fn cache_fresh_when_recent_stale_when_old() {
        // 現在時刻（ローカル壁時計を Unix 秒換算した基準）から数秒前 → fresh。
        let now = now_unix_secs();
        let recent = secs_to_local_string(now - 10);
        assert_eq!(
            cache_freshness(Some(&recent), now),
            CacheFreshness::Fresh,
            "10 秒前は fresh: {recent}"
        );
        // ちょうど TTL は fresh、TTL を 1 秒でも過ぎたら stale。
        let ttl = TOOLS_CACHE_TTL.as_secs() as i64;
        let edge = secs_to_local_string(now - ttl);
        assert_eq!(cache_freshness(Some(&edge), now), CacheFreshness::Fresh);
        let old = secs_to_local_string(now - ttl - 1);
        assert_eq!(
            cache_freshness(Some(&old), now),
            CacheFreshness::Stale,
            "TTL 超過は stale: {old}"
        );
        // 未来の日時（時計の巻き戻し）は fresh。
        let future = secs_to_local_string(now + 3_600);
        assert_eq!(cache_freshness(Some(&future), now), CacheFreshness::Fresh);
    }

    // ── 再取得の重複抑止・バックオフ ─────────────────────────────────────────────

    #[test]
    fn refresh_state_dedups_in_flight() {
        let state = ToolsRefreshState::default();
        let t0 = Instant::now();
        assert!(state.try_begin(1, t0), "初回は始められる");
        assert!(!state.try_begin(1, t0), "実行中は重複させない");
        assert!(state.try_begin(2, t0), "別サーバーは独立");
        state.finish(1, true, t0);
        assert!(state.try_begin(1, t0), "成功後はすぐ再取得できる");
    }

    #[test]
    fn refresh_state_backs_off_after_failure() {
        let state = ToolsRefreshState::default();
        let t0 = Instant::now();
        assert!(state.try_begin(1, t0));
        state.finish(1, false, t0);
        assert!(!state.try_begin(1, t0), "失敗直後は再試行しない");
        assert!(
            !state.try_begin(
                1,
                t0 + TOOLS_REFRESH_FAILURE_BACKOFF - Duration::from_secs(1)
            ),
            "バックオフ中は再試行しない"
        );
        let later = t0 + TOOLS_REFRESH_FAILURE_BACKOFF;
        assert!(state.try_begin(1, later), "バックオフ明けは再試行できる");
        // 再び失敗したら、その時刻からまたバックオフする。
        state.finish(1, false, later);
        assert!(!state.try_begin(1, later + Duration::from_secs(60)));
        // 成功すればバックオフは解ける。
        let after = later + TOOLS_REFRESH_FAILURE_BACKOFF;
        assert!(state.try_begin(1, after));
        state.finish(1, true, after);
        assert!(state.try_begin(1, after));
    }

    #[test]
    fn refresh_state_forget_clears_backoff() {
        let state = ToolsRefreshState::default();
        let t0 = Instant::now();
        assert!(state.try_begin(1, t0));
        state.finish(1, false, t0);
        state.forget(1);
        assert!(state.try_begin(1, t0), "設定変更後はすぐ取り直せる");
    }

    #[test]
    fn dropped_ticket_counts_as_failure() {
        let state = Arc::new(ToolsRefreshState::default());
        let ticket = RefreshTicket::acquire(&state, 1, Instant::now());
        assert!(ticket.is_some());
        assert!(
            RefreshTicket::acquire(&state, 1, Instant::now()).is_none(),
            "札がある間は重複しない"
        );
        // finish せずに捨てた（タスクの panic・取り消し）→ 実行中は解け、失敗としてバックオフする。
        drop(ticket);
        let now = Instant::now();
        assert!(!state.try_begin(1, now));
        assert!(state.try_begin(1, now + TOOLS_REFRESH_FAILURE_BACKOFF));
    }

    #[test]
    fn datetime_parse_roundtrip() {
        // parse → 文字列化 → parse が一致（換算の可逆性）。
        let secs = 1_700_000_000;
        let s = secs_to_local_string(secs);
        assert_eq!(parse_local_datetime_secs(&s), Some(secs));
        // `T` 区切りも受ける（Node は " " を "T" へ置換して Date.parse）。
        let with_t = s.replace(' ', "T");
        assert_eq!(parse_local_datetime_secs(&with_t), Some(secs));
    }

    /// テスト用: Unix 秒を `YYYY-MM-DD HH:MM:SS` へ（`parse_local_datetime_secs` の逆写像）。
    fn secs_to_local_string(secs: i64) -> String {
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let (h, mi, s) = (rem / 3_600, (rem % 3_600) / 60, rem % 60);
        // days_from_civil の逆（civil_from_days）。
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = if m <= 2 { y + 1 } else { y };
        format!("{year:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}")
    }
}

// ─── provider の list/invoke 組み立て（fake McpClient + 実 SQLite・純ロジック） ─────────────────
#[cfg(test)]
mod provider_tests {
    use std::path::PathBuf;

    use std::sync::Mutex;
    use yuuka_test_support::TestDb;

    use rusqlite::{params, Connection};
    use yuuka_core::{BotId, CapabilitySet, TurnMode, UserId};

    use super::*;
    use crate::{AuthorizationCallback, AuthorizationStart};

    /// call_tool の呼び出しを記録し、名前ごとに固定応答を返す fake クライアント。
    #[derive(Default)]
    struct FakeMcpClient {
        /// 記録された `(tool_name, arguments)` の履歴。
        calls: Mutex<Vec<(String, Value)>>,
        /// tool_name → 応答（無ければ空文字を返す）。`Err` を返させたい場合は特別名 "boom"。
        replies: Mutex<HashMap<String, String>>,
        /// `refresh_tools` が返すツール名（`None` は失敗）。
        refreshed: Option<Vec<String>>,
        /// `refresh_tools` が応答するまでの遅延（応答しないサーバーの再現）。
        refresh_delay: Option<Duration>,
        /// `refresh_tools` が呼ばれた回数。
        refresh_calls: std::sync::atomic::AtomicUsize,
        /// ターンをまたいで共有する再取得の状態（`RmcpClient` と同じく自分で持つ）。
        refresh_state: Arc<ToolsRefreshState>,
    }

    impl FakeMcpClient {
        fn refresh_calls(&self) -> usize {
            self.refresh_calls.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl McpClient for FakeMcpClient {
        async fn refresh_tools(&self, _s: &McpServerRecord) -> Result<Vec<McpTool>, String> {
            self.refresh_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if let Some(delay) = self.refresh_delay {
                tokio::time::sleep(delay).await;
            }
            match &self.refreshed {
                Some(names) => Ok(names
                    .iter()
                    .map(|name| McpTool {
                        name: name.clone(),
                        ..McpTool::default()
                    })
                    .collect()),
                None => Err("refresh failed".to_owned()),
            }
        }
        fn tools_refresh_state(&self) -> Option<Arc<ToolsRefreshState>> {
            Some(Arc::clone(&self.refresh_state))
        }
        async fn call_tool(
            &self,
            _s: &McpServerRecord,
            tool_name: &str,
            arguments: Value,
        ) -> Result<String, String> {
            self.calls
                .lock()
                .unwrap()
                .push((tool_name.to_owned(), arguments));
            if tool_name == "boom" {
                return Err("tool exploded".to_owned());
            }
            let replies = self.replies.lock().unwrap();
            Ok(replies.get(tool_name).cloned().unwrap_or_default())
        }
        async fn call_tool_result(
            &self,
            _s: &McpServerRecord,
            _t: &str,
            _a: Value,
        ) -> Result<Value, String> {
            Err("unused".to_owned())
        }
        async fn read_resource(&self, _s: &McpServerRecord, _u: &str) -> Result<Value, String> {
            Err("unused".to_owned())
        }
        async fn start_authorization(
            &self,
            _s: &McpServerRecord,
            _a: AuthorizationStart,
        ) -> Result<String, String> {
            Err("unused".to_owned())
        }
        async fn complete_authorization(&self, _c: AuthorizationCallback) -> Result<i64, String> {
            Err("unused".to_owned())
        }
    }

    fn fresh_db() -> (TestDb, PathBuf) {
        let db = TestDb::migrated();
        let path = db.path().to_path_buf();
        // 全テスト共通の FK 充足: alice ユーザー + alice の Bot。
        seed_base(&path);
        (db, path)
    }

    fn raw(path: &PathBuf) -> Connection {
        Connection::open(path).expect("raw conn")
    }

    /// FK 充足のためユーザーを 1 人挿入する（`mcp_servers.user_id` / `bot_mcp_access.owner_id` の参照先）。
    fn seed_user(path: &PathBuf, discord_id: &str) {
        raw(path)
            .execute(
                "INSERT OR IGNORE INTO users (id, username, salt, role) \
                 VALUES (?1, ?1, 'deadbeef', 'user')",
                params![discord_id],
            )
            .expect("seed user");
    }

    /// FK 充足のため Bot を 1 件挿入する（`bot_mcp_access.bot_id` の参照先）。
    fn seed_bot(path: &PathBuf, bot_id: &str, owner_id: &str) {
        raw(path)
            .execute(
                "INSERT OR IGNORE INTO bots (id, user_id, name) VALUES (?1, ?2, ?1)",
                params![bot_id, owner_id],
            )
            .expect("seed bot");
    }

    /// テストで使う alice の Bot。
    const BOT: &str = "alice_bot";

    /// 共通の下ごしらえ: alice ユーザー + alice の Bot（owner=alice）。システム Bot 行も alice 持ちで置き、
    /// 持ち主がいても MCP を出さないことを確かめられるようにする。
    fn seed_base(path: &PathBuf) {
        seed_user(path, "alice");
        seed_bot(path, BOT, "alice");
        seed_bot(path, "system_default", "alice");
    }

    /// enabled・新鮮キャッシュ付きの MCP サーバーを直接挿入し、指定 Bot へ owner 許可を付与する。
    fn seed_server(
        path: &PathBuf,
        user_id: Option<&str>,
        name: &str,
        tools_cache: &str,
        enabled: i64,
    ) -> i64 {
        let conn = raw(path);
        // tools_cache_updated を「今」にしてキャッシュヒット経路（refresh 不要）にする。
        conn.execute(
            "INSERT INTO mcp_servers (user_id, name, endpoint_url, tools_cache, \
             tools_cache_updated, requires_confirmation, enabled) \
             VALUES (?1, ?2, 'https://mcp.example/mcp', ?3, datetime('now','localtime'), 0, ?4)",
            params![user_id, name, tools_cache, enabled],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    fn grant(path: &PathBuf, bot_id: &str, owner_id: &str, server_id: i64) {
        raw(path)
            .execute(
                "INSERT OR IGNORE INTO bot_mcp_access (bot_id, owner_id, mcp_server_id) \
                 VALUES (?1, ?2, ?3)",
                params![bot_id, owner_id, server_id],
            )
            .unwrap();
    }

    /// `tools_cache_updated` を指定して alice の MCP サーバーを挿入し、BOT へ許可する（鮮度の検証用）。
    fn seed_server_updated(
        path: &PathBuf,
        name: &str,
        tools_cache: &str,
        updated: Option<&str>,
    ) -> i64 {
        let conn = raw(path);
        conn.execute(
            "INSERT INTO mcp_servers (user_id, name, endpoint_url, tools_cache, \
             tools_cache_updated, requires_confirmation, enabled) \
             VALUES ('alice', ?1, 'https://mcp.example/mcp', ?2, ?3, 0, 1)",
            params![name, tools_cache, updated],
        )
        .unwrap();
        let sid = conn.last_insert_rowid();
        grant(path, BOT, "alice", sid);
        sid
    }

    /// TTL を確実に過ぎた更新日時。
    const LONG_AGO: &str = "2000-01-01 00:00:00";

    /// 秘書経路で見える MCP ツール名（並びは名前順）。
    fn tool_names(provider: &McpProvider) -> Vec<String> {
        let mut names: Vec<String> = provider
            .list(&secretary_ctx())
            .iter()
            .map(|d| d.name.as_str().to_owned())
            .collect();
        names.sort();
        names
    }

    /// 裏の再取得が終わる（実行中でなくなる）まで待つ。
    async fn wait_refresh_idle(client: &FakeMcpClient, sid: i64) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let busy = client.refresh_state.book().in_flight.contains(&sid);
                if !busy {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("再取得が終わらない");
    }

    fn secretary_ctx() -> ToolContext {
        let mut c = ToolContext::new(BotId::new(BOT), UserId::new("alice"));
        c.mode = TurnMode::Secretary;
        c.capabilities =
            CapabilitySet::from_granted(vec!["mcp".to_owned(), "secretary".to_owned()]);
        c
    }

    #[tokio::test]
    async fn discover_lists_namespaced_tools_from_cache() {
        let (db, path) = fresh_db();
        let sid = seed_server(
            &path,
            Some("alice"),
            "MyMcp",
            r#"[{"name":"echo","description":"repeat","inputSchema":{"type":"object","properties":{"x":{"type":"string"}}}},{"name":"","description":"drop-empty-name"}]"#,
            1,
        );
        grant(&path, BOT, "alice", sid);

        let client = Arc::new(FakeMcpClient::default());
        let provider = McpProvider::discover(db.db(), client, BOT).await;

        let decls = provider.list(&secretary_ctx());
        // name 空は落とす → 1 ツール。名前は `mcp:mcp{id}_echo`。
        assert_eq!(decls.len(), 1);
        let expected = format!("mcp:mcp{sid}_echo");
        assert_eq!(decls[0].name.as_str(), expected);
        assert!(decls[0].description.starts_with("[MCP拡張: MyMcp] repeat"));
        // inputSchema はそのまま parametersJsonSchema へ。
        assert_eq!(decls[0].parameters_json_schema["type"], json!("object"));
        assert!(decls[0].parameters_json_schema["properties"]["x"].is_object());
        // 応答待ち表示では Function 名をサーバー名 + 上流ツール名へ置き換える。
        let labels = provider.activity_labels();
        assert_eq!(labels.len(), 1);
        assert_eq!(
            labels.get(&expected).map(String::as_str),
            Some("mcp:MyMcp_echo")
        );
    }

    /// MCP Apps の画面専用ツール（`visibility: ["app"]`）は AI に見せない。画面付きでも
    /// `"model"` を含むツールは見せる。
    #[tokio::test]
    async fn discover_hides_app_only_tools() {
        let (db, path) = fresh_db();
        let sid = seed_server(
            &path,
            Some("alice"),
            "Apps",
            r#"[{"name":"show","_meta":{"ui":{"resourceUri":"ui://apps/show"}}},{"name":"save","_meta":{"ui":{"resourceUri":"ui://apps/show","visibility":["app"]}}}]"#,
            1,
        );
        grant(&path, BOT, "alice", sid);

        let provider =
            McpProvider::discover(db.db(), Arc::new(FakeMcpClient::default()), BOT).await;
        let names: Vec<String> = provider
            .list(&secretary_ctx())
            .iter()
            .map(|d| d.name.as_str().to_owned())
            .collect();
        assert_eq!(names, vec![format!("mcp:mcp{sid}_show")]);
    }

    /// tools_cache へは `_meta.ui` も保存し、読み戻せる。
    #[test]
    fn tools_cache_json_keeps_ui_meta() {
        let tools = vec![McpTool {
            name: "show".to_owned(),
            ui: Some(json!({ "resourceUri": "ui://apps/show", "visibility": ["app"] })),
            ..McpTool::default()
        }];
        let cached: Value = serde_json::from_str(&tools_to_cache_json(&tools)).unwrap();
        assert_eq!(cached[0]["_meta"]["ui"]["resourceUri"], "ui://apps/show");
    }

    #[tokio::test]
    async fn invoke_routes_to_tools_call_and_returns_success_shape() {
        let (db, path) = fresh_db();
        let sid = seed_server(
            &path,
            Some("alice"),
            "MyMcp",
            r#"[{"name":"echo","description":"d"}]"#,
            1,
        );
        grant(&path, BOT, "alice", sid);

        let client = Arc::new(FakeMcpClient::default());
        client
            .replies
            .lock()
            .unwrap()
            .insert("echo".to_owned(), "hello-from-tool".to_owned());

        let provider = McpProvider::discover(db.db(), client.clone(), BOT).await;
        let ctx = secretary_ctx();
        let name = ToolName::namespaced("mcp", &format!("mcp{sid}_echo")).unwrap();

        let out = provider
            .invoke(&name, json!({ "x": 1 }), &ctx)
            .await
            .unwrap();
        assert_eq!(out.payload["success"], json!(true));
        assert_eq!(out.payload["server"], json!("MyMcp"));
        assert_eq!(out.payload["tool"], json!("echo"));
        assert_eq!(out.payload["result"], json!("hello-from-tool"));

        // 実際に tools/call が正しい名前と引数で呼ばれた。
        let calls = client.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "echo");
        assert_eq!(calls[0].1, json!({ "x": 1 }));
    }

    #[tokio::test]
    async fn invoke_tool_error_returns_failure_shape() {
        let (db, path) = fresh_db();
        let sid = seed_server(&path, Some("alice"), "MyMcp", r#"[{"name":"boom"}]"#, 1);
        grant(&path, BOT, "alice", sid);

        let client = Arc::new(FakeMcpClient::default());
        let provider = McpProvider::discover(db.db(), client, BOT).await;
        let name = ToolName::namespaced("mcp", &format!("mcp{sid}_boom")).unwrap();
        let out = provider
            .invoke(&name, json!({}), &secretary_ctx())
            .await
            .unwrap();
        assert_eq!(out.payload["success"], json!(false));
        assert!(out.payload["message"]
            .as_str()
            .unwrap()
            .contains("tool exploded"));
    }

    #[tokio::test]
    async fn invoke_gated_off_for_generic_mode_and_missing_cap() {
        let (db, path) = fresh_db();
        let sid = seed_server(&path, Some("alice"), "MyMcp", r#"[{"name":"echo"}]"#, 1);
        grant(&path, BOT, "alice", sid);
        let client = Arc::new(FakeMcpClient::default());
        let provider = McpProvider::discover(db.db(), client.clone(), BOT).await;
        let name = ToolName::namespaced("mcp", &format!("mcp{sid}_echo")).unwrap();

        // 汎用モードでは MCP ツールは list に出ない。
        let mut generic = secretary_ctx();
        generic.mode = TurnMode::GuildAssistant;
        assert_eq!(provider.list(&generic).len(), 0);
        // 汎用モードでの invoke は UnknownTool（露出ゲート）で弾かれ tools/call は呼ばれない。
        let err = provider
            .invoke(&name, json!({}), &generic)
            .await
            .unwrap_err();
        assert!(matches!(err, ToolError::UnknownTool(_)));

        // 秘書経路でも mcp 能力が無ければ隠れる。
        let mut no_cap = secretary_ctx();
        no_cap.capabilities = CapabilitySet::from_granted(vec!["secretary".to_owned()]);
        assert_eq!(provider.list(&no_cap).len(), 0);
        assert!(client.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn disabled_server_is_hidden_at_discovery() {
        let (db, path) = fresh_db();
        // enabled=0 のサーバーは discover の解決時点で除外される（Node filter enabled===1）。
        let sid = seed_server(&path, Some("alice"), "Off", r#"[{"name":"echo"}]"#, 0);
        grant(&path, BOT, "alice", sid);
        let client = Arc::new(FakeMcpClient::default());
        let provider = McpProvider::discover(db.db(), client, BOT).await;
        assert_eq!(provider.list(&secretary_ctx()).len(), 0);
    }

    #[tokio::test]
    async fn system_default_gets_no_mcp_tools() {
        let (db, path) = fresh_db();
        // 許可が残っていても、システムレベル登録があっても、案内役のシステム Bot には出さない（issue #143）。
        let sid = seed_server(&path, Some("alice"), "AliceMcp", r#"[{"name":"a"}]"#, 1);
        seed_server(&path, None, "SysMcp", r#"[{"name":"s"}]"#, 1);
        grant(&path, "system_default", "alice", sid);

        let client = Arc::new(FakeMcpClient::default());
        let provider = McpProvider::discover(db.db(), client, "system_default").await;
        let mut ctx = secretary_ctx();
        ctx.bot_id = BotId::system_default();
        assert!(provider.list(&ctx).is_empty());
    }

    #[tokio::test]
    async fn invoke_rejects_when_server_disabled_after_discovery() {
        let (db, path) = fresh_db();
        let sid = seed_server(&path, Some("alice"), "MyMcp", r#"[{"name":"echo"}]"#, 1);
        grant(&path, BOT, "alice", sid);
        let client = Arc::new(FakeMcpClient::default());
        let provider = McpProvider::discover(db.db(), client.clone(), BOT).await;
        // 探索後にサーバーを無効化 → 呼び出し時の再検証で弾く（§4.4.3）。
        raw(&path)
            .execute(
                "UPDATE mcp_servers SET enabled = 0 WHERE id = ?1",
                params![sid],
            )
            .unwrap();
        let name = ToolName::namespaced("mcp", &format!("mcp{sid}_echo")).unwrap();
        let out = provider
            .invoke(&name, json!({}), &secretary_ctx())
            .await
            .unwrap();
        assert_eq!(out.payload["success"], json!(false));
        assert!(out.payload["message"]
            .as_str()
            .unwrap()
            .contains("現在利用できません"));
        // 再検証で弾いたので tools/call は呼ばれない。
        assert!(client.calls.lock().unwrap().is_empty());
    }

    // ── キャッシュ鮮度と再取得（issue #331 項目 1） ─────────────────────────────────

    /// TTL を過ぎたキャッシュは、応答しないサーバーでも待たずにそのまま使う。再取得は裏で 1 本だけ。
    #[tokio::test]
    async fn stale_cache_is_served_without_waiting_for_refresh() {
        let (db, path) = fresh_db();
        let sid = seed_server_updated(&path, "Slow", r#"[{"name":"old"}]"#, Some(LONG_AGO));
        let client = Arc::new(FakeMcpClient {
            refreshed: Some(vec!["new".to_owned()]),
            refresh_delay: Some(Duration::from_secs(60)),
            ..FakeMcpClient::default()
        });

        for _ in 0..2 {
            let provider = tokio::time::timeout(
                Duration::from_secs(2),
                McpProvider::discover(db.db(), client.clone(), BOT),
            )
            .await
            .expect("古いキャッシュのときは再取得を待たない");
            assert_eq!(tool_names(&provider), vec![format!("mcp:mcp{sid}_old")]);
        }
        // 裏のタスクが動き出すのを待ってから数える（2 ターン目は実行中なので重複して取りに行かない）。
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(client.refresh_calls(), 1);
        assert!(client.refresh_state.book().in_flight.contains(&sid));
    }

    /// 裏の再取得が成功すると DB のキャッシュが更新され、次のターンから新しいツールを使う。
    #[tokio::test]
    async fn background_refresh_is_used_from_next_turn() {
        let (db, path) = fresh_db();
        let sid = seed_server_updated(&path, "Mcp", r#"[{"name":"old"}]"#, Some(LONG_AGO));
        let client = Arc::new(FakeMcpClient {
            refreshed: Some(vec!["new".to_owned()]),
            ..FakeMcpClient::default()
        });

        let first = McpProvider::discover(db.db(), client.clone(), BOT).await;
        assert_eq!(tool_names(&first), vec![format!("mcp:mcp{sid}_old")]);
        wait_refresh_idle(&client, sid).await;

        let second = McpProvider::discover(db.db(), client.clone(), BOT).await;
        assert_eq!(tool_names(&second), vec![format!("mcp:mcp{sid}_new")]);
        assert_eq!(
            client.refresh_calls(),
            1,
            "キャッシュが新しくなったので取り直さない"
        );
    }

    /// 再取得に失敗したサーバーは、バックオフの間は毎ターン取りに行かない。
    #[tokio::test]
    async fn failed_refresh_is_not_retried_every_turn() {
        let (db, path) = fresh_db();
        let sid = seed_server_updated(&path, "Down", r#"[{"name":"old"}]"#, Some(LONG_AGO));
        // refreshed = None → refresh_tools は失敗する。
        let client = Arc::new(FakeMcpClient::default());

        let first = McpProvider::discover(db.db(), client.clone(), BOT).await;
        assert_eq!(tool_names(&first), vec![format!("mcp:mcp{sid}_old")]);
        wait_refresh_idle(&client, sid).await;
        assert_eq!(client.refresh_calls(), 1);

        for _ in 0..3 {
            let provider = McpProvider::discover(db.db(), client.clone(), BOT).await;
            assert_eq!(tool_names(&provider), vec![format!("mcp:mcp{sid}_old")]);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(client.refresh_calls(), 1, "バックオフ中は取り直さない");
    }

    /// 一度も取得できていないサーバーは、そのターンの中で取りに行って使う。
    #[tokio::test]
    async fn missing_cache_is_fetched_in_the_turn() {
        let (db, path) = fresh_db();
        let sid = seed_server_updated(&path, "New", "[]", None);
        let client = Arc::new(FakeMcpClient {
            refreshed: Some(vec!["fresh".to_owned()]),
            ..FakeMcpClient::default()
        });

        let first = McpProvider::discover(db.db(), client.clone(), BOT).await;
        assert_eq!(tool_names(&first), vec![format!("mcp:mcp{sid}_fresh")]);
        // 取得結果は保存されるので、次のターンは取りに行かない。
        let second = McpProvider::discover(db.db(), client.clone(), BOT).await;
        assert_eq!(tool_names(&second), vec![format!("mcp:mcp{sid}_fresh")]);
        assert_eq!(client.refresh_calls(), 1);
    }

    /// 未取得のサーバーが複数あっても並行に取りに行き、待つのは全体の上限まで。
    #[tokio::test]
    async fn missing_cache_wait_is_bounded_across_servers() {
        let (db, path) = fresh_db();
        let a = seed_server_updated(&path, "A", "[]", None);
        let b = seed_server_updated(&path, "B", "[]", None);
        let client = Arc::new(FakeMcpClient {
            refreshed: Some(vec!["late".to_owned()]),
            refresh_delay: Some(Duration::from_secs(60)),
            ..FakeMcpClient::default()
        });

        let started = std::time::Instant::now();
        let provider = McpProvider::discover_with_wait(
            db.db(),
            client.clone(),
            BOT,
            Duration::from_millis(200),
        )
        .await;
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "全体の上限で打ち切る"
        );
        assert!(tool_names(&provider).is_empty());
        // 2 台とも同時に取りに行っている（逐次なら 2 台目はまだ始まっていない）。
        assert_eq!(client.refresh_calls(), 2);
        // 取得は裏で続いている（次のターンで重複して取りに行かない）。
        let book = client.refresh_state.book();
        assert!(book.in_flight.contains(&a) && book.in_flight.contains(&b));
    }
}
