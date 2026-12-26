//! yuuka-web — axum Web 層（ルート・型付き認可 extractor・静的配信・WS）。
//!
//! Phase 1 増分1: **認証フレームワーク + `/api/me`**。
//! - 認可レベル（none/user/admin）を型（[`AuthenticatedUser`]/[`AdminUser`]/[`OptionalUser`]）で強制。
//! - 認証バックエンドは [`AuthBackend`] トレイト越し（Cookie=Redis / Bearer=SQLite の実装は後続増分）。
//! - エラーは [`ApiError`]（`WebError` を Node 互換 `{success:false,message}` へ写像）。
//!
//! 後続増分: `/api/setup/status`・`/api/status`・静的配信（SPA/immutable）・Redis/SQLite 認証実装・
//! CSRF/ボディ上限レイヤ・WS。DAG: `web → core, types`。

pub mod auth;
pub mod byte_range;
pub mod client_ip;
pub mod config;
pub mod csrf;
pub mod error;
pub mod extract;
pub mod response;
pub mod routes;
pub mod scope;
pub mod settings;
pub mod state;
pub mod static_files;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use auth::{bearer_token, AdminUser, AuthBackend, AuthenticatedUser, BearerUser, OptionalUser};
pub use byte_range::{bytes_response, RangeHeader};
pub use client_ip::{client_ip, rate_limit_key};
pub use config::WebConfig;
pub use error::{ApiError, DomainError};
pub use extract::ScopedJson;
pub use scope::{has_bot_access, resolve_scope, ScopeError};
pub use settings::{
    get_system_setting, public_legal_urls, read_system_setting, write_system_setting,
};
pub use state::{AppState, Db};
pub use static_files::{
    mount_pwa, mount_static, mount_tts_models, ADMIN_PREFIX, TTS_MODELS_PREFIX,
};

use axum::extract::{DefaultBodyLimit, Request};
use axum::http::header::{
    HeaderValue, CONTENT_SECURITY_POLICY, REFERRER_POLICY, STRICT_TRANSPORT_SECURITY,
    X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
};
use axum::middleware::Next;
use axum::routing::get;
use axum::Router;
use tower_http::set_header::SetResponseHeaderLayer;

/// リクエストボディ上限（Node `MAX_BODY_BYTES` = 10MB・超過は 413）。
pub const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;

/// Content-Security-Policy（管理画面と PWA で共用・PLAN §6.6）。
///
/// `script-src` から `'unsafe-inline'` を除外した実効的 XSS 多層防御。`style-src` の
/// `'unsafe-inline'` はテンプレート内 `style=` のため維持（Node 踏襲）。インライン JS を
/// 足す場合は nonce/hash 方式へ移行すること。
///
/// `'wasm-unsafe-eval'` は PWA の音声チャット（端末内で Irodori-TTS を動かす onnxruntime-web）が
/// WebAssembly をコンパイルするため。JS の `eval` は許可しない（`'unsafe-eval'` とは別物）。
///
/// `img-src`・`media-src` の `blob:` は、PWA が送る前と送信中の添付を端末のファイルのまま表示するため。
/// 選んだファイルの中身を実行できないよう、`script-src`・`worker-src` には足さない。
const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval' https://static.cloudflareinsights.com; \
style-src 'self' 'unsafe-inline' https://fonts.googleapis.com https://fonts.gstatic.com; \
font-src 'self' https://fonts.gstatic.com https://fonts.googleapis.com; \
img-src 'self' data: blob: https://assets-global.website-files.com https://cdn.discordapp.com; \
media-src 'self' blob:; \
connect-src 'self' https://cloudflareinsights.com; worker-src 'self'; frame-src 'self'; \
frame-ancestors 'self';";

/// 全ルートに共通のミドルウェア（CSRF・body 上限・セキュリティヘッダ）を積む。
///
/// ドメインルート（T1）はこのレイヤ群の下にマージされる。全 API 応答に Node 互換の
/// `X-Content-Type-Options: nosniff` / `X-Frame-Options: SAMEORIGIN` を付与し、
/// 状態変更 × Cookie 認証には CSRF ガードを適用する。
/// `https` が真（HTTPS 本番＝`config.baseUrl` が `https://`）の時のみ HSTS を付与する
/// （Node `server.ts` の SSL ストリッピング対策・全応答へ `Strict-Transport-Security`）。
pub fn apply_common_layers<S>(
    router: Router<S>,
    https: bool,
    allowed_host: Option<String>,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    apply_common_layers_with(router, https, allowed_host, None)
}

/// 本体 CSP の `frame-src` に `extra_frame_origin` を足す（MCP Apps のサンドボックス用オリジンを
/// 管理画面の iframe で開くため）。`None` なら [`CSP`] そのまま。
#[must_use]
pub fn csp_with_frame_origin(extra_frame_origin: Option<&str>) -> String {
    match extra_frame_origin {
        Some(origin) => CSP.replace("frame-src 'self';", &format!("frame-src 'self' {origin};")),
        None => CSP.to_owned(),
    }
}

/// [`apply_common_layers`] に、本体 CSP の `frame-src` へ足すオリジンを渡せるようにしたもの。
pub fn apply_common_layers_with<S>(
    router: Router<S>,
    https: bool,
    allowed_host: Option<String>,
    extra_frame_origin: Option<&str>,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let csp = HeaderValue::from_str(&csp_with_frame_origin(extra_frame_origin))
        .unwrap_or_else(|_| HeaderValue::from_static(CSP));
    let router = router
        .layer(axum::middleware::from_fn(
            move |req: Request, next: Next| csrf::csrf_guard(allowed_host.clone(), req, next),
        ))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(SetResponseHeaderLayer::overriding(
            X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            X_FRAME_OPTIONS,
            // Node の API 応答は SAMEORIGIN（同一オリジンの iframe は許可）。parity 維持。
            HeaderValue::from_static("SAMEORIGIN"),
        ))
        // Node `SECURITY_HEADERS` の残り 2 件（H-2）。SPA を Rust が配信し始める前に必須。
        .layer(SetResponseHeaderLayer::overriding(
            REFERRER_POLICY,
            HeaderValue::from_static("strict-origin-when-cross-origin"),
        ))
        // 自前の CSP を付けたルート（MCP Apps のサンドボックスプロキシ）はそれを残す。他は本体の CSP。
        .layer(SetResponseHeaderLayer::if_not_present(
            CONTENT_SECURITY_POLICY,
            csp,
        ));
    // HSTS: HTTPS 本番のみ。2 年・サブドメイン込み（preload は運用判断で含めない）。
    if https {
        router.layer(SetResponseHeaderLayer::overriding(
            STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=63072000; includeSubDomains"),
        ))
    } else {
        router
    }
}

/// フレームワーク自身のルート（認証・ヘルス等。ドメインルートは含まない）。
///
/// supervisor はこれに各ドメインの `routes()` を `merge` し、[`apply_common_layers`] を
/// 被せてから `with_state` する。
pub fn framework_routes() -> Router<AppState> {
    Router::new()
        .route("/api/me", get(routes::me))
        .route("/api/legal", get(routes::legal))
}

/// アプリのルータを構築する（Phase 1 増分2 時点は `/api/me` + 共通レイヤ）。
pub fn build_router(state: AppState) -> Router {
    let https = state.config.https;
    let allowed_host = state.config.allowed_host.clone();
    apply_common_layers(framework_routes(), https, allowed_host).with_state(state)
}

#[cfg(test)]
mod tests {
    use super::{AdminUser, AppState, AuthBackend, Db, WebConfig};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::response::Response;
    use axum::Router;
    use tower::ServiceExt;
    use yuuka_core::AuthError;
    use yuuka_types::{Role, SessionUser};

    static TEST_DB_SEQ: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn csp_frame_src_can_add_sandbox_origin() {
        assert_eq!(super::csp_with_frame_origin(None), super::CSP);
        let csp = super::csp_with_frame_origin(Some("https://mcp-sandbox.example"));
        assert!(csp.contains("frame-src 'self' https://mcp-sandbox.example;"));
        assert_ne!(
            csp,
            super::CSP,
            "置換対象の frame-src が CSP から消えていないこと"
        );
    }

    #[test]
    fn csp_allows_blob_urls_only_for_images_and_media() {
        let directive = |name: &str| {
            super::CSP
                .split(';')
                .find_map(|part| part.trim().strip_prefix(name)?.strip_prefix(' '))
                .unwrap_or_default()
        };
        for (name, allowed) in [
            ("img-src", true),
            ("media-src", true),
            ("default-src", false),
            ("script-src", false),
            ("worker-src", false),
            ("frame-src", false),
        ] {
            let value = directive(name);
            assert!(!value.is_empty(), "{name} が無い");
            assert_eq!(value.contains("blob:"), allowed, "{name}: {value}");
        }
    }

    /// 一意な一時 DB パスを払い出す。
    fn fresh_db_path() -> std::path::PathBuf {
        let seq = TEST_DB_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "yuuka_web_test_{}_{seq}.sqlite",
            std::process::id()
        ))
    }

    /// テスト用の一時 DB を用意する（本番の open は CREATE しないため先に seed する）。
    /// `users` 行は入れない（`/api/me` の 404 経路や、DB に到達しない 401/CSRF テスト用）。
    fn test_db() -> Db {
        let path = fresh_db_path();
        {
            rusqlite::Connection::open(&path).expect("seed db");
        }
        Db::open(&path).expect("open db")
    }

    /// `/api/me` の DB 再取得（P3-5）で 200 を返す経路用に、`users` 行を 1 件 seed した DB。
    /// V17 実スキーマは username/salt が NOT NULL なので最小限充足する。
    fn test_db_with_user(discord_id: &str, username: &str, role: Role) -> Db {
        let path = fresh_db_path();
        {
            rusqlite::Connection::open(&path).expect("seed db");
        }
        let db = Db::open(&path).expect("open db"); // migrations で users 表を作成。
        let conn = rusqlite::Connection::open(&path).expect("open");
        conn.execute(
            "INSERT OR REPLACE INTO users (id, username, salt, role) \
             VALUES (?1, ?2, '00', ?3)",
            rusqlite::params![discord_id, username, role_text(role)],
        )
        .expect("seed user");
        db
    }

    /// [`Role`] を `users.role` 文字列へ（seed 用・`Role::from_db` の逆写像）。
    fn role_text(role: Role) -> &'static str {
        match role {
            Role::Admin => "admin",
            Role::User => "user",
        }
    }

    /// テスト用のインメモリ認証バックエンド（Cookie トークン一致で固定ユーザーを返す）。
    struct FakeAuth {
        cookie_token: String,
        user: SessionUser,
    }

    #[async_trait]
    impl AuthBackend for FakeAuth {
        async fn session_user(&self, token: &str) -> Result<Option<SessionUser>, AuthError> {
            Ok((token == self.cookie_token).then(|| self.user.clone()))
        }
        async fn desktop_user(&self, _token: &str) -> Result<Option<SessionUser>, AuthError> {
            Ok(None)
        }
    }

    fn session_user(role: Role) -> SessionUser {
        SessionUser {
            user_id: "123".to_owned(),
            username: "yuu".to_owned(),
            role,
        }
    }

    /// M-1 検証用: セッションストア（Redis）が実行時障害を起こす縮退状態を模す。
    /// `session_user` は常に `AuthError::Backend` を返し、Bearer(SQLite) は生きている。
    struct RedisDownAuth {
        bearer_token: String,
        user: SessionUser,
    }

    #[async_trait]
    impl AuthBackend for RedisDownAuth {
        async fn session_user(&self, _token: &str) -> Result<Option<SessionUser>, AuthError> {
            Err(AuthError::Backend)
        }
        async fn desktop_user(&self, token: &str) -> Result<Option<SessionUser>, AuthError> {
            Ok((token == self.bearer_token).then(|| self.user.clone()))
        }
    }

    fn redis_down_app() -> Router {
        let auth = Arc::new(RedisDownAuth {
            bearer_token: "desk-token".to_owned(),
            user: session_user(Role::User),
        });
        let db = test_db_with_user("123", "yuu", Role::User);
        super::build_router(AppState::new(auth, WebConfig::default(), db))
    }

    #[tokio::test]
    async fn m1_redis_down_falls_back_to_bearer() {
        // Redis 断（session_user が Backend エラー）でも、有効な Bearer を持つデスクトップ
        // クライアントは 502 に巻き込まれず認証が通る（Node getBearerUser フォールバック）。
        let resp = redis_down_app()
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .header("cookie", "__Host-yuuka-session=stale")
                    .header("authorization", "Bearer desk-token")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "Redis 断でも Bearer で認証成立"
        );
    }

    #[tokio::test]
    async fn m1_redis_down_without_bearer_is_401_not_502() {
        // Cookie のみ・Redis 断: Node は null→未認証。502 ではなく 401 に縮退する
        // （純 Cookie ユーザーは再ログイン誘導。全経路 502 に巻き込まない）。
        let resp = redis_down_app()
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .header("cookie", "__Host-yuuka-session=stale")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "Redis 断は 502 でなく 401 に縮退（Bearer 経路を潰さない）"
        );
    }

    fn app_with(role: Role) -> Router {
        let auth = Arc::new(FakeAuth {
            cookie_token: "good-token".to_owned(),
            user: session_user(role),
        });
        let config = WebConfig {
            terms_url: "https://example.test/terms".to_owned(),
            ..WebConfig::default()
        };
        // /api/me は DB 再取得で role/username を返すため、session role と一致する行を seed。
        let db = test_db_with_user("123", "yuu", role);
        super::build_router(AppState::new(auth, config, db))
    }

    async fn body_json(resp: Response) -> serde_json::Value {
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .expect("read body");
        serde_json::from_slice(&bytes).expect("parse json")
    }

    #[tokio::test]
    async fn me_requires_authentication() {
        let resp = app_with(Role::User)
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            resp.headers()
                .get("x-content-type-options")
                .map(|v| v.as_bytes()),
            Some(&b"nosniff"[..])
        );
        let j = body_json(resp).await;
        assert_eq!(j["success"], serde_json::json!(false));
        assert!(j["message"].is_string());
    }

    #[tokio::test]
    async fn me_returns_user_with_valid_cookie() {
        let resp = app_with(Role::User)
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .header("cookie", "__Host-yuuka-session=good-token")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(resp.status(), StatusCode::OK);
        let j = body_json(resp).await;
        assert_eq!(j["success"], serde_json::json!(true));
        assert_eq!(j["user"]["discordId"], serde_json::json!("123"));
        assert_eq!(j["user"]["role"], serde_json::json!("user"));
        assert_eq!(
            j["termsUrl"],
            serde_json::json!("https://example.test/terms")
        );
    }

    #[tokio::test]
    async fn legal_is_public_and_reports_the_operator() {
        let get_legal = |config: WebConfig| async move {
            let auth = Arc::new(FakeAuth {
                cookie_token: "good-token".to_owned(),
                user: session_user(Role::User),
            });
            let resp = super::build_router(AppState::new(auth, config, test_db()))
                .oneshot(
                    Request::builder()
                        .uri("/api/legal")
                        .body(Body::empty())
                        .expect("request"),
                )
                .await
                .expect("response");
            assert_eq!(resp.status(), StatusCode::OK);
            body_json(resp).await
        };
        let configured = get_legal(WebConfig {
            terms_url: "https://example.test/terms".to_owned(),
            operator_name: "Example".to_owned(),
            operator_contact: "admin@example.test".to_owned(),
            ..WebConfig::default()
        })
        .await;
        assert_eq!(
            configured,
            serde_json::json!({
                "success": true,
                "operatorName": "Example",
                "operatorContact": "admin@example.test",
                "privacyPolicyUrl": "",
                "termsUrl": "https://example.test/terms",
            })
        );
        // 未設定なら空文字（画面が「未設定」と出す）。
        let unset = get_legal(WebConfig::default()).await;
        assert_eq!(unset["operatorName"], serde_json::json!(""));
        assert_eq!(unset["operatorContact"], serde_json::json!(""));
    }

    #[tokio::test]
    async fn me_returns_404_when_user_deleted_from_db() {
        // P3-5: セッションは有効だが DB からユーザーが消えている → Node parity で 404
        // （`{success:false,message}`）。DB 再取得をしていないと 200 を返してしまう。
        let auth = Arc::new(FakeAuth {
            cookie_token: "good-token".to_owned(),
            user: session_user(Role::User),
        });
        // users 行を入れない DB（test_db）。session は通るが再取得で不在→404。
        let app = super::build_router(AppState::new(auth, WebConfig::default(), test_db()));
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .header("cookie", "__Host-yuuka-session=good-token")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        let j = body_json(resp).await;
        assert_eq!(j["success"], serde_json::json!(false));
        assert_eq!(
            j["message"],
            serde_json::json!("ユーザーが見つかりません。")
        );
    }

    #[tokio::test]
    async fn https_prod_requires_host_prefixed_cookie() {
        // HTTPS 本番（config.https=true）は `__Host-` のみ受理し、非 prefix cookie は拒否する。
        let auth = Arc::new(FakeAuth {
            cookie_token: "good-token".to_owned(),
            user: session_user(Role::User),
        });
        let config = WebConfig {
            https: true,
            ..WebConfig::default()
        };
        let db = test_db_with_user("123", "yuu", Role::User);
        let app = super::build_router(AppState::new(auth, config, db));

        // 非 __Host- cookie → 拒否（401）。
        let rejected = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .header("cookie", "yuuka-session=good-token")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(rejected.status(), StatusCode::UNAUTHORIZED);

        // __Host- cookie → 受理（200）。
        let accepted = app
            .oneshot(
                Request::builder()
                    .uri("/api/me")
                    .header("cookie", "__Host-yuuka-session=good-token")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(accepted.status(), StatusCode::OK);
    }

    fn csrf_app(allowed_host: Option<&str>) -> Router {
        // 許可ホストは config.base_url 由来（テストでは直接指定）。POST ルートで CSRF を検証する。
        super::apply_common_layers(
            Router::new().route("/x", axum::routing::post(|| async { "ok" })),
            false,
            allowed_host.map(str::to_owned),
        )
    }

    async fn csrf_status(allowed_host: Option<&str>, headers: &[(&str, &str)]) -> StatusCode {
        let mut builder = Request::builder().method("POST").uri("/x");
        for (k, v) in headers {
            builder = builder.header(*k, *v);
        }
        csrf_app(allowed_host)
            .oneshot(builder.body(Body::empty()).expect("request"))
            .await
            .expect("response")
            .status()
    }

    const HOST: Option<&str> = Some("yuuka.example");

    #[tokio::test]
    async fn csrf_blocks_cross_site_cookie_post() {
        // Cookie 認証 × POST × cross-site → 403。
        assert_eq!(
            csrf_status(
                HOST,
                &[
                    ("cookie", "__Host-yuuka-session=t"),
                    ("sec-fetch-site", "cross-site"),
                ]
            )
            .await,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn csrf_allows_same_origin_and_missing_and_bearer() {
        // same-origin は許可。
        assert_eq!(
            csrf_status(
                HOST,
                &[
                    ("cookie", "__Host-yuuka-session=t"),
                    ("sec-fetch-site", "same-origin"),
                ]
            )
            .await,
            StatusCode::OK
        );
        // Origin/Referer/Sec-Fetch-Site 欠落は SameSite=Lax に委ね許可。
        assert_eq!(
            csrf_status(HOST, &[("cookie", "__Host-yuuka-session=t")]).await,
            StatusCode::OK
        );
        // Origin hostname が allowed_host（base_url 由来）と不一致 → 403。
        assert_eq!(
            csrf_status(
                HOST,
                &[
                    ("cookie", "__Host-yuuka-session=t"),
                    ("origin", "https://evil.example"),
                ]
            )
            .await,
            StatusCode::FORBIDDEN
        );
        // Origin hostname が allowed_host と一致 → 許可（Host ヘッダには依存しない）。
        assert_eq!(
            csrf_status(
                HOST,
                &[
                    ("cookie", "__Host-yuuka-session=t"),
                    ("host", "attacker-controlled.example"),
                    ("origin", "https://yuuka.example"),
                ]
            )
            .await,
            StatusCode::OK
        );
        // Bearer（非空・非 ambient）は cross-site でも対象外 → 許可。
        assert_eq!(
            csrf_status(
                HOST,
                &[
                    ("authorization", "Bearer tok"),
                    ("sec-fetch-site", "cross-site"),
                ]
            )
            .await,
            StatusCode::OK
        );
        // Cookie 無し（webhook 等）は対象外 → 許可。
        assert_eq!(
            csrf_status(HOST, &[("sec-fetch-site", "cross-site")]).await,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn csrf_same_site_still_validates_origin() {
        // #2: Sec-Fetch-Site=same-site は allowlist 検証へ委ねる。悪意サブドメイン Origin → 403。
        assert_eq!(
            csrf_status(
                HOST,
                &[
                    ("cookie", "__Host-yuuka-session=t"),
                    ("sec-fetch-site", "same-site"),
                    ("origin", "https://evil.yuuka.example"),
                ]
            )
            .await,
            StatusCode::FORBIDDEN
        );
        // same-site でも Origin が allowed_host と一致すれば許可。
        assert_eq!(
            csrf_status(
                HOST,
                &[
                    ("cookie", "__Host-yuuka-session=t"),
                    ("sec-fetch-site", "same-site"),
                    ("origin", "https://yuuka.example"),
                ]
            )
            .await,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn csrf_empty_bearer_is_not_exempt() {
        // #3: 空 Bearer（スキームのみ）は Bearer 扱いしない → Cookie 認証の cross-site は 403 のまま。
        assert_eq!(
            csrf_status(
                HOST,
                &[
                    ("cookie", "__Host-yuuka-session=t"),
                    ("authorization", "Bearer "),
                    ("sec-fetch-site", "cross-site"),
                ]
            )
            .await,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn csrf_localhost_default_when_no_base_url() {
        // base_url 未設定（allowed_host=None）は localhost 群を許可、他は 403。
        assert_eq!(
            csrf_status(
                None,
                &[
                    ("cookie", "__Host-yuuka-session=t"),
                    ("origin", "http://localhost:5173"),
                ]
            )
            .await,
            StatusCode::OK
        );
        assert_eq!(
            csrf_status(
                None,
                &[
                    ("cookie", "__Host-yuuka-session=t"),
                    ("origin", "https://evil.example"),
                ]
            )
            .await,
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test]
    async fn admin_extractor_forbids_non_admin() {
        // AdminUser を使う一時ルートで、user ロールが 403 になることを確認。
        let auth = Arc::new(FakeAuth {
            cookie_token: "good-token".to_owned(),
            user: session_user(Role::User),
        });
        let state = AppState::new(auth, WebConfig::default(), test_db());
        let app = Router::new()
            .route("/admin", axum::routing::get(|_: AdminUser| async { "ok" }))
            .with_state(state);
        let resp = app
            .oneshot(
                Request::builder()
                    .uri("/admin")
                    .header("cookie", "__Host-yuuka-session=good-token")
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    fn header_app(https: bool) -> Router {
        super::apply_common_layers(
            Router::new().route("/x", axum::routing::get(|| async { "ok" })),
            https,
            None,
        )
    }

    async fn headers_of(app: Router) -> axum::http::HeaderMap {
        app.oneshot(
            Request::builder()
                .uri("/x")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response")
        .headers()
        .clone()
    }

    #[tokio::test]
    async fn security_headers_present_on_all_responses() {
        // H-2: CSP / Referrer-Policy を nosniff / X-Frame と併せて全応答へ付与する。
        let h = headers_of(header_app(false)).await;
        assert_eq!(
            h.get("content-security-policy").map(|v| v.as_bytes()),
            Some(super::CSP.as_bytes())
        );
        // CSP は script-src から unsafe-inline を除外している（XSS 多層防御の核）。
        assert!(super::CSP.contains(
            "script-src 'self' 'wasm-unsafe-eval' https://static.cloudflareinsights.com;"
        ));
        assert!(!super::CSP.contains("'unsafe-inline' https://static.cloudflareinsights.com"));
        assert!(!super::CSP.contains("'unsafe-eval'"));
        assert_eq!(
            h.get("referrer-policy").map(|v| v.as_bytes()),
            Some(&b"strict-origin-when-cross-origin"[..])
        );
        assert_eq!(
            h.get("x-content-type-options").map(|v| v.as_bytes()),
            Some(&b"nosniff"[..])
        );
        assert_eq!(
            h.get("x-frame-options").map(|v| v.as_bytes()),
            Some(&b"SAMEORIGIN"[..])
        );
        // https=false（開発/移行期の非 TLS）では HSTS を付けない。
        assert!(h.get("strict-transport-security").is_none());
    }

    #[tokio::test]
    async fn hsts_only_on_https_deployment() {
        // HSTS は HTTPS 本番（config.https=true）でのみ付与する（Node parity）。
        let h = headers_of(header_app(true)).await;
        assert_eq!(
            h.get("strict-transport-security").map(|v| v.as_bytes()),
            Some(&b"max-age=63072000; includeSubDomains"[..])
        );
    }
}
