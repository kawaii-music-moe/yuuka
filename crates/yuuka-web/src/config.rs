//! yuuka-web 実行時設定（Phase 1 増分1）。
//!
//! 現状は policy URL と HTTPS 判定のみ。後続で `yuuka_core::Config` から構築する。

/// web 層の実行時設定。
#[derive(Debug, Clone, Default)]
pub struct WebConfig {
    /// 動いている yuuka の版（`/api/status` で返す）。ビルドの情報なので `from_core` では空のままにし、
    /// バイナリ（yuuka-supervisor）が設定する。
    pub version: String,
    /// プライバシーポリシー URL（`/api/me` 等で常に返す。未設定は空文字＝Node と一致）。
    pub privacy_policy_url: String,
    /// 利用規約 URL（同上）。
    pub terms_url: String,
    /// 運営者の表示名と連絡先（`GET /api/legal` で返す。未設定は空文字）。
    pub operator_name: String,
    pub operator_contact: String,
    /// HTTPS デプロイか（Cookie 名 `__Host-` の選択に使う・§11.3）。
    pub https: bool,
    /// CSRF の許可オリジン ホスト名（`config.base_url` のホスト名・Node `isAllowedHost`）。
    /// `None`（`BASE_URL` 未設定）は localhost 群を許可する開発既定。**クライアント供給の `Host`
    /// には依存しない**（Host 注入で allowlist を迂回されないための設定ベース信頼アンカー）。
    pub allowed_host: Option<String>,
    /// XFF 信頼判定に使う信頼プロキシ（レート制限のクライアント IP 解決・Node `getClientIp`）。
    /// 直前 peer がこのリストに含まれるときのみ `X-Forwarded-For` を信頼する。
    pub trusted_proxies: Vec<std::net::IpAddr>,
    /// タイムライン メディアの保存ディレクトリ（Node `MEDIA_DIR = cwd/data/media`）。
    /// `from_core` は `data/media`（cwd 相対）を設定する。`Default` は空（媒体経路を使わないテスト用）。
    pub media_dir: std::path::PathBuf,
    /// 公開ベース URL（`config.base_url`・Webhook 受信 URL の生成等に使う）。`None`（`BASE_URL` 未設定）は
    /// 相対 URL へフォールバックする（Node `buildHookUrl`）。
    pub base_url: Option<String>,
    /// SQLite DB パス（`config.db_path`・`/api/status` の設定表示に返す・Node `config.dbPath`）。
    pub db_path: String,
    /// リマインダー cron 式（`config.reminder_cron`・`/api/status` の設定表示に返す・Node `config.reminderCron`）。
    pub reminder_cron: String,
    /// index.html へ差し込む google-site-verification 値（`config.google_site_verification`・
    /// [`crate::mount_pwa`]/[`crate::mount_static`] へ渡す・#124）。`None` は差し込まない。
    pub google_site_verification: Option<String>,
    /// サーバーでの音声生成の URL（`config.tts_server_url`・`/api/client/tts/*` の中継先）。`None` は中継しない。
    pub tts_server_url: Option<String>,
    /// 音声生成サーバーへの要求に付ける署名の秘密鍵（`config.tts_signing_key`・検証済み）。`None` は署名しない。
    pub tts_signing_key: Option<yuuka_core::secrets::SecretString>,
    /// MCP Apps のサンドボックス用オリジン（`config.mcp_sandbox_origin`・検証済み）。`None` は不透明オリジンで動かす。
    pub mcp_sandbox_origin: Option<String>,
}

impl WebConfig {
    /// 検証済みの [`yuuka_core::Config`] から web 実行時設定を導出する。
    #[must_use]
    pub fn from_core(cfg: &yuuka_core::Config) -> Self {
        Self {
            version: String::new(),
            privacy_policy_url: cfg.privacy_policy_url.clone(),
            terms_url: cfg.terms_url.clone(),
            operator_name: cfg.operator_name.clone(),
            operator_contact: cfg.operator_contact.clone(),
            https: cfg.is_https_deployment(),
            allowed_host: crate::csrf::allowed_host_from_base_url(cfg.base_url.as_deref()),
            trusted_proxies: cfg.trusted_proxies.clone(),
            media_dir: std::path::PathBuf::from("data/media"),
            base_url: cfg.base_url.clone(),
            db_path: cfg.db_path.to_string_lossy().into_owned(),
            reminder_cron: cfg.reminder_cron.clone(),
            google_site_verification: cfg.google_site_verification.clone(),
            tts_server_url: cfg.tts_server_url.clone(),
            tts_signing_key: cfg.tts_signing_key.clone(),
            mcp_sandbox_origin: cfg.mcp_sandbox_origin.clone(),
        }
    }
}
