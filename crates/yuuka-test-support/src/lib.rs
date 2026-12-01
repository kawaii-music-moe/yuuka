//! テスト専用の共通ヘルパ。各ドメインクレートの `[dev-dependencies]` からのみ使う。
//!
//! 以前は各クレートのテストが同じ下準備（一時 SQLite の作成・偽認証・`Request::builder()` の
//! 組み立て・レスポンス JSON の取り出し）をそれぞれ書き写していた。ここに一本化する。
//!
//! - [`TestDb`]: 一時ディレクトリ上の SQLite。drop でファイルごと消える（`/tmp` に残さない）。
//! - [`FakeAuth`]: トークン → ユーザーの固定表で答える [`AuthBackend`]。
//! - [`TestApp`]: ルータ＋DB を束ね、`app.get(uri).await` / `app.post(uri).json(..).await` で呼ぶ。
//!
//! ```ignore
//! let app = TestApp::new(super::routes(), TestDb::migrated());
//! let res = app.post("/api/tasks/add").json(json!({"title": "t"})).await;
//! assert_eq!(res.status, StatusCode::OK);
//! assert_eq!(res.json()["task"]["title"], "t");
//! ```

// テスト専用クレートのため、失敗は即パニック（＝テスト失敗）でよい。本番コードからは使わない。
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::future::{Future, IntoFuture};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use async_trait::async_trait;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode};
use axum::Router;
use serde_json::Value;
use tower::ServiceExt;
use yuuka_core::{AuthError, BotId, Tool, ToolContext, UserId, UserScope};
use yuuka_types::{Role, SessionUser};
use yuuka_web::{AppState, AuthBackend, Db, WebConfig};

/// 本番と同じセッション Cookie 名。
pub const SESSION_COOKIE: &str = "__Host-yuuka-session";

/// [`FakeAuth::default`] がユーザー `u` に割り当てるトークン。[`TestApp`] の既定トークンでもある。
pub const GOOD_TOKEN: &str = "good";

// ───────────────────────────── DB ─────────────────────────────

/// 一時ディレクトリ上のテスト用 DB。`Deref<Target = Db>` なので `&*test_db` や `test_db.clone()`
/// で [`Db`] として使える。最後のクローンの drop でディレクトリごと削除する。
#[derive(Clone)]
pub struct TestDb {
    db: Db,
    path: PathBuf,
    _dir: Arc<tempfile::TempDir>,
}

impl TestDb {
    /// 本番と同じマイグレーションだけでスキーマを作る（推奨）。
    #[must_use]
    pub fn migrated() -> Self {
        Self::with_ddl(&[])
    }

    /// 先に `ddl` を流してからマイグレーションを適用する。
    ///
    /// マイグレーションは `CREATE TABLE IF NOT EXISTS` なので、ここで作った表はそのまま残る。
    /// 外部キー無しの最小スキーマで試したいテスト向け。
    #[must_use]
    pub fn with_ddl(ddl: &[&str]) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("test.sqlite");
        {
            // ReadPool は READ_ONLY で開くため、先にファイルを作っておく。
            let conn = rusqlite::Connection::open(&path).expect("create db file");
            for sql in ddl {
                conn.execute_batch(sql).expect("seed ddl");
            }
        }
        let db = Db::open(&path).expect("open db");
        Self {
            db,
            path,
            _dir: Arc::new(dir),
        }
    }

    /// 実マイグレーションを先に流し、そのあと単体テスト用の DDL（FK 無しの表への置き換え等）を流す。
    ///
    /// `todos` を作り直す DDL でも実スキーマのトリガーを張り直す（`yuuka_db::test_support::execute_unit_ddl`）。
    #[must_use]
    pub fn with_unit_ddl(ddl: &[&str]) -> Self {
        Self::migrated_then(ddl, true)
    }

    /// [`Self::with_unit_ddl`] と同じだが、DDL を素の `execute_batch` で流す（トリガーを張り直さない）。
    #[must_use]
    pub fn with_raw_unit_ddl(ddl: &[&str]) -> Self {
        Self::migrated_then(ddl, false)
    }

    fn migrated_then(ddl: &[&str], restore_triggers: bool) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("test.sqlite");
        {
            let mut conn = rusqlite::Connection::open(&path).expect("create db file");
            yuuka_db::run_migrations(&mut conn).expect("migrate before unit fixture");
            for sql in ddl {
                if restore_triggers {
                    yuuka_db::test_support::execute_unit_ddl(&conn, sql).expect("unit ddl");
                } else {
                    conn.execute_batch(sql).expect("unit ddl");
                }
            }
        }
        let db = Db::open(&path).expect("open db");
        Self {
            db,
            path,
            _dir: Arc::new(dir),
        }
    }

    /// 所有権付きの [`Db`] ハンドル（`AppState::new` などに渡す用）。
    #[must_use]
    pub fn db(&self) -> Db {
        self.db.clone()
    }

    /// DB ファイルのパス。
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 読み書きできる生コネクション（シードや直接の検証用）。
    #[must_use]
    pub fn conn(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(&self.path).expect("open raw conn")
    }

    /// 生 SQL を流す（シード用）。
    pub fn exec(&self, sql: &str) {
        self.conn().execute_batch(sql).expect("exec sql");
    }

    /// `users` 行を作る（外部キー `users(id)` を張る表のテスト用）。
    pub fn seed_users(&self, ids: &[&str]) {
        let conn = self.conn();
        for id in ids {
            conn.execute(
                "INSERT OR IGNORE INTO users (id, username, salt) VALUES (?1, ?1, 'x')",
                [id],
            )
            .expect("seed user");
        }
    }
}

impl Deref for TestDb {
    type Target = Db;
    fn deref(&self) -> &Db {
        &self.db
    }
}

/// `user` + `system_default` bot のスコープ。
#[must_use]
pub fn scope(user: &str) -> UserScope {
    UserScope::new(UserId::new(user), BotId::system_default())
}

/// 一般ロールのセッションユーザー（`user_id` = `username` = `id`）。
#[must_use]
pub fn user(id: &str) -> SessionUser {
    SessionUser {
        user_id: id.to_owned(),
        username: id.to_owned(),
        role: Role::User,
    }
}

/// 管理者ロールのセッションユーザー。
#[must_use]
pub fn admin(id: &str) -> SessionUser {
    SessionUser {
        role: Role::Admin,
        ..user(id)
    }
}

// ───────────────────────────── ツール ─────────────────────────────

/// `user` + `system_default` bot のツール実行コンテキスト。
#[must_use]
pub fn tool_ctx(user: &str) -> ToolContext {
    ToolContext::new(BotId::system_default(), UserId::new(user))
}

/// 宣言名 `name` のツールを探す（無ければパニック）。
#[track_caller]
#[must_use]
pub fn find_tool<'a>(tools: &'a [Arc<dyn Tool>], name: &str) -> &'a Arc<dyn Tool> {
    tools
        .iter()
        .find(|t| t.declaration().name.as_str() == name)
        .unwrap_or_else(|| panic!("tool {name} が見つかりません"))
}

// ───────────────────────────── 認証 ─────────────────────────────

/// トークン → ユーザーの固定表で答える偽認証。表に無いトークンは未認証（`Ok(None)`）。
#[derive(Clone)]
pub struct FakeAuth {
    sessions: Vec<(String, SessionUser)>,
    desktops: Vec<(String, SessionUser)>,
}

impl FakeAuth {
    /// 誰も認証しない（全リクエスト 401 になる）偽認証。
    #[must_use]
    pub fn none() -> Self {
        Self {
            sessions: Vec::new(),
            desktops: Vec::new(),
        }
    }

    /// 各 `id` をトークン兼ユーザー id とする一般ユーザーを登録する（`FakeAuth::users(&["owner", "other"])`）。
    #[must_use]
    pub fn users(ids: &[&str]) -> Self {
        ids.iter()
            .fold(Self::none(), |auth, id| auth.session(id, user(id)))
    }

    /// Cookie トークン `token` を `user` に対応づける。
    #[must_use]
    pub fn session(mut self, token: &str, user: SessionUser) -> Self {
        self.sessions.push((token.to_owned(), user));
        self
    }

    /// Bearer トークン `token` を `user` に対応づける（デスクトップトークン）。
    #[must_use]
    pub fn desktop(mut self, token: &str, user: SessionUser) -> Self {
        self.desktops.push((token.to_owned(), user));
        self
    }

    /// `Arc<dyn AuthBackend>` に包む。
    #[must_use]
    pub fn into_backend(self) -> Arc<dyn AuthBackend> {
        Arc::new(self)
    }
}

/// [`GOOD_TOKEN`] → ユーザー `u`（一般ロール）。
impl Default for FakeAuth {
    fn default() -> Self {
        Self::none().session(GOOD_TOKEN, user("u"))
    }
}

fn lookup(table: &[(String, SessionUser)], token: &str) -> Option<SessionUser> {
    table
        .iter()
        .find(|(t, _)| t == token)
        .map(|(_, u)| u.clone())
}

#[async_trait]
impl AuthBackend for FakeAuth {
    async fn session_user(&self, token: &str) -> Result<Option<SessionUser>, AuthError> {
        Ok(lookup(&self.sessions, token))
    }
    async fn desktop_user(&self, token: &str) -> Result<Option<SessionUser>, AuthError> {
        Ok(lookup(&self.desktops, token))
    }
}

/// `auth` と `db` から [`AppState`] を作る（`WebConfig` は既定値）。
#[must_use]
pub fn state(auth: FakeAuth, db: &TestDb) -> AppState {
    AppState::new(auth.into_backend(), WebConfig::default(), db.db())
}

// ───────────────────────────── ルータ ─────────────────────────────

/// ルータ＋（あれば）DB の束。リクエストは既定で [`GOOD_TOKEN`] の Cookie 付きで送る。
pub struct TestApp {
    router: Router,
    db: Option<TestDb>,
    default_token: Option<String>,
}

impl TestApp {
    /// `routes` を [`FakeAuth::default`] と `db` の [`AppState`] で組む。最も一般的な形。
    #[must_use]
    pub fn new(routes: Router<AppState>, db: TestDb) -> Self {
        Self::with_auth(routes, FakeAuth::default(), db)
    }

    /// 認証表を指定して組む。
    #[must_use]
    pub fn with_auth(routes: Router<AppState>, auth: FakeAuth, db: TestDb) -> Self {
        let router = routes.with_state(state(auth, &db));
        Self {
            router,
            db: Some(db),
            default_token: Some(GOOD_TOKEN.to_owned()),
        }
    }

    /// `WebConfig` も指定して組む。
    #[must_use]
    pub fn with_config(
        routes: Router<AppState>,
        auth: FakeAuth,
        config: WebConfig,
        db: TestDb,
    ) -> Self {
        let router = routes.with_state(AppState::new(auth.into_backend(), config, db.db()));
        Self {
            router,
            db: Some(db),
            default_token: Some(GOOD_TOKEN.to_owned()),
        }
    }

    /// 状態を付け終えたルータをそのまま包む（独自の状態を持つルータ用）。
    #[must_use]
    pub fn from_router(router: Router) -> Self {
        Self {
            router,
            db: None,
            default_token: Some(GOOD_TOKEN.to_owned()),
        }
    }

    /// DB も一緒に保持する（`from_router` で組んだときに DB の寿命をルータに合わせる）。
    #[must_use]
    pub fn keep_db(mut self, db: TestDb) -> Self {
        self.db = Some(db);
        self
    }

    /// 既定トークンを変える（`None` で既定は未認証）。
    #[must_use]
    pub fn default_token(mut self, token: Option<&str>) -> Self {
        self.default_token = token.map(str::to_owned);
        self
    }

    /// 保持している DB。
    #[must_use]
    pub fn db(&self) -> &TestDb {
        self.db
            .as_ref()
            .expect("TestApp に DB がありません（from_router + keep_db を使う）")
    }

    /// 内部のルータ。
    pub fn router(&self) -> Router {
        self.router.clone()
    }

    /// 任意メソッドのリクエストを作る。
    pub fn request(&self, method: &str, uri: impl AsRef<str>) -> TestRequest {
        TestRequest {
            router: self.router.clone(),
            method: Method::from_bytes(method.as_bytes()).expect("http method"),
            uri: uri.as_ref().to_owned(),
            headers: HeaderMap::new(),
            token: self.default_token.clone().map(Credential::Cookie),
            body: Body::empty(),
        }
    }

    /// 組み立て済みのリクエストを送る（独自ヘッダや拡張を載せたいとき用）。
    pub async fn oneshot(&self, req: Request<Body>) -> TestResponse {
        into_test_response(
            self.router
                .clone()
                .oneshot(req)
                .await
                .expect("router is infallible"),
        )
        .await
    }

    /// `GET uri`。
    pub fn get(&self, uri: impl AsRef<str>) -> TestRequest {
        self.request("GET", uri)
    }

    /// `POST uri`。
    pub fn post(&self, uri: impl AsRef<str>) -> TestRequest {
        self.request("POST", uri)
    }

    /// `PUT uri`。
    pub fn put(&self, uri: impl AsRef<str>) -> TestRequest {
        self.request("PUT", uri)
    }

    /// `PATCH uri`。
    pub fn patch(&self, uri: impl AsRef<str>) -> TestRequest {
        self.request("PATCH", uri)
    }

    /// `DELETE uri`。
    pub fn delete(&self, uri: impl AsRef<str>) -> TestRequest {
        self.request("DELETE", uri)
    }
}

enum Credential {
    Cookie(String),
    Bearer(String),
}

/// 旧来の `send(&app, method, uri, token, body)` 形のヘルパ。`token` が空なら未認証、`body` は JSON
/// として送る（空なら空本文）。レスポンス本文が JSON でなければ `Value::Null`。
pub async fn send(
    app: &TestApp,
    method: &str,
    uri: &str,
    token: &str,
    body: &str,
) -> (StatusCode, Value) {
    let req = app.request(method, uri).json(body);
    let req = if token.is_empty() {
        req.anonymous()
    } else {
        req.token(token)
    };
    let res = req.await;
    (res.status, res.json_or_null())
}

/// 送信前のリクエスト。`.await` で送って [`TestResponse`] を得る。
#[must_use = "`.await` しないと送信されない"]
pub struct TestRequest {
    router: Router,
    method: Method,
    uri: String,
    headers: HeaderMap,
    token: Option<Credential>,
    body: Body,
}

impl TestRequest {
    /// 認証情報を付けない。
    pub fn anonymous(mut self) -> Self {
        self.token = None;
        self
    }

    /// セッション Cookie `token` で送る。
    pub fn token(mut self, token: &str) -> Self {
        self.token = Some(Credential::Cookie(token.to_owned()));
        self
    }

    /// `Authorization: Bearer token` で送る（Cookie は付けない）。
    pub fn bearer(mut self, token: &str) -> Self {
        self.token = Some(Credential::Bearer(token.to_owned()));
        self
    }

    /// 任意ヘッダを付ける。
    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.insert(
            HeaderName::try_from(name).expect("header name"),
            HeaderValue::try_from(value).expect("header value"),
        );
        self
    }

    /// JSON 本文（`json!(..)`・`&str`・`String` のいずれも可）。`content-type` も付ける。
    pub fn json(self, body: impl IntoJsonBody) -> Self {
        self.header("content-type", "application/json")
            .body(body.into_json_body())
    }

    /// 生の本文（`content-type` は付けない）。
    pub fn body(mut self, body: impl Into<Body>) -> Self {
        self.body = body.into();
        self
    }

    /// 送信する（`.await` と同じ）。
    pub async fn send(self) -> TestResponse {
        let mut builder = Request::builder().method(self.method).uri(&self.uri);
        match &self.token {
            Some(Credential::Cookie(t)) => {
                builder = builder.header("cookie", format!("{SESSION_COOKIE}={t}"));
            }
            Some(Credential::Bearer(t)) => {
                builder = builder.header("authorization", format!("Bearer {t}"));
            }
            None => {}
        }
        let mut req = builder.body(self.body).expect("build request");
        req.headers_mut().extend(self.headers);
        let resp = self
            .router
            .oneshot(req)
            .await
            .expect("router is infallible");
        into_test_response(resp).await
    }
}

impl IntoFuture for TestRequest {
    type Output = TestResponse;
    type IntoFuture = Pin<Box<dyn Future<Output = TestResponse> + Send>>;
    fn into_future(self) -> Self::IntoFuture {
        Box::pin(self.send())
    }
}

async fn into_test_response(resp: axum::response::Response) -> TestResponse {
    let status = resp.status();
    let headers = resp.headers().clone();
    let body = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("read body");
    TestResponse {
        status,
        headers,
        body,
    }
}

/// [`TestRequest::json`] に渡せる本文。
pub trait IntoJsonBody {
    /// JSON 文字列にする。
    fn into_json_body(self) -> String;
}
impl IntoJsonBody for Value {
    fn into_json_body(self) -> String {
        self.to_string()
    }
}
impl IntoJsonBody for &str {
    fn into_json_body(self) -> String {
        self.to_owned()
    }
}
impl IntoJsonBody for Vec<u8> {
    fn into_json_body(self) -> String {
        String::from_utf8(self).expect("utf-8 json")
    }
}
impl IntoJsonBody for String {
    fn into_json_body(self) -> String {
        self
    }
}

/// 受信済みレスポンス（本文は読み切ってある）。
#[derive(Debug)]
pub struct TestResponse {
    /// ステータスコード。
    pub status: StatusCode,
    /// レスポンスヘッダ。
    pub headers: HeaderMap,
    /// 本文。
    pub body: Bytes,
}

impl TestResponse {
    /// 本文を JSON として読む（空本文は `Value::Null`）。JSON でなければパニック。
    #[must_use]
    pub fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|e| {
            panic!(
                "本文が JSON ではありません ({e}): status={} body={}",
                self.status,
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// 本文を JSON として読む。空本文や JSON でない本文は `Value::Null`。
    #[must_use]
    pub fn json_or_null(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    /// 本文を UTF-8 文字列として読む。
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// レスポンスヘッダ（axum の `Response::headers` と同じ書き方で使える）。
    #[must_use]
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// 本文を axum の `Body` に戻す（`to_bytes` などに渡す既存コード用）。
    pub fn into_body(self) -> Body {
        Body::from(self.body)
    }

    /// ヘッダ値（無ければ `None`）。
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    /// ステータスを検証する（失敗時は本文も表示する）。
    #[track_caller]
    pub fn assert_status(&self, status: StatusCode) -> &Self {
        assert_eq!(
            self.status,
            status,
            "unexpected status; body={}",
            String::from_utf8_lossy(&self.body)
        );
        self
    }

    /// ステータスを検証して JSON を返す（失敗時は本文も表示する）。
    #[track_caller]
    #[must_use]
    pub fn expect_json(&self, status: StatusCode) -> Value {
        assert_eq!(
            self.status,
            status,
            "unexpected status; body={}",
            String::from_utf8_lossy(&self.body)
        );
        self.json()
    }

    /// `200 OK` を検証して JSON を返す。
    #[track_caller]
    #[must_use]
    pub fn ok_json(&self) -> Value {
        self.expect_json(StatusCode::OK)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;
    use yuuka_web::AuthenticatedUser;

    async fn whoami(AuthenticatedUser(u): AuthenticatedUser) -> axum::Json<Value> {
        axum::Json(serde_json::json!({ "id": u.user_id }))
    }

    fn routes() -> Router<AppState> {
        Router::new().route("/me", get(whoami))
    }

    #[tokio::test]
    async fn default_token_authenticates_and_anonymous_is_401() {
        let app = TestApp::new(routes(), TestDb::migrated());
        assert_eq!(app.get("/me").await.ok_json()["id"], "u");
        assert_eq!(
            app.get("/me").anonymous().await.status,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            app.get("/me").token("bad").await.status,
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn bearer_uses_desktop_table() {
        let auth = FakeAuth::none().desktop("dt", user("d"));
        let app = TestApp::with_auth(routes(), auth, TestDb::migrated());
        assert_eq!(app.get("/me").bearer("dt").await.ok_json()["id"], "d");
    }

    #[test]
    fn test_db_is_removed_on_drop() {
        let db = TestDb::migrated();
        let path = db.path().to_path_buf();
        assert!(path.exists());
        drop(db);
        assert!(!path.exists());
    }
}
