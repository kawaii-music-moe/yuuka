//! SPA（`dist/public`）静的配信 — Node `serveStaticFile`（`src/server.ts`）と挙動を一致させる。
//!
//! - **キャッシュ**（M-3 (a)(b)）: `assets/` 配下のハッシュ資産（`-{8文字のハッシュ}.{js|css|…}`）は
//!   `immutable` 長期キャッシュ、それ以外（index.html/manifest.json/sw.js/theme-init.js/404.html 等）
//!   は `no-cache, no-store, must-revalidate`。未存在（404）にも immutable を付けない。
//! - **未存在の分岐**（M-3 (c)）: **拡張子なし → index.html(200)**（SPA クライアントルーティング）、
//!   **拡張子あり → 404.html(404)**。`/sw.js` 等の欠落・削除を index.html で覆い隠さない
//!   （SW 更新・欠落検知を壊さない）。
//! - `.br`/`.gz` が隣にあれば、ブラウザが受け取れる形式で返す（[`serve_files`]）。その場では圧縮しない。
//!   `assets/` の分は `scripts/precompress.mjs` が作る。
//! - パストラバーサルは `ServeDir` が正規化してルート外を弾く。
//!
//! **配信パス（#34）**: フロント（`frontend/`・管理画面 SPA）は `vite.config.ts` の
//! `base: "/manage/"` に合わせて [`ADMIN_PREFIX`] 配下にのみ載せる（`nest_service`）。ルート
//! `"/"` は PWA（[`mount_pwa`]・issue #33）が明示ルートとして配信する。`/manage` 以外の
//! 未登録パスは本サービスの対象外＝素の 404（以前はどんな未知パスも index.html(200) を返していたが、
//! それは管理画面移設前の名残で、PWA 領域を誤って呑み込む状態だった）。
//!
//! **旧 `/admin`（互換）**: 管理画面は以前 `/admin` 配下で配信していた（物理 URL `/admin/admin` が
//! 生じるため `/manage` へ移した）。ブックマーク・旧ビルドの Android アプリ・発行済みの承認 URL が
//! 切れないよう、`GET /admin`・`/admin/...` をクエリごと `/manage/...` へ転送する
//! （[`legacy_admin_redirect`]）。
//!
//! **旧 `/login`（互換）**: 管理画面の移設前、共有ログインは `/login`（ルート直下）にあった。現在は
//! `/manage/login`（管理画面 SPA 内のルート）にしか存在しないため、ブックマークや旧ビルドの PWA
//! （`/login?returnTo=…` へ送っていた）が 404 にならないよう、`GET /login`・`/login/` を
//! クエリ（`returnTo` 等）ごと `/manage/login` へリダイレクトする（[`legacy_login_redirect`]）。
//!
//! セキュリティヘッダ（CSP/Referrer/HSTS/nosniff/X-Frame）は `apply_common_layers` が
//! 全応答へ付与する（本モジュールは `Cache-Control` のみ担当）。
//!
//! **google-site-verification（#124）**: 管理画面・PWA の `index.html` は毎回ファイルを読み、
//! [`SITE_VERIFICATION_PLACEHOLDER`] を `GOOGLE_SITE_VERIFICATION` の
//! `<meta name="google-site-verification" …>` に置換して返す（旧 `src/server.ts` の index.html 分岐）。
//! Google はサイトのトップ `/`（＝PWA のシェル）を確認するため、PWA 側にも同じプレースホルダーを置く。
//! 置換後の本文を返すため index.html は `ServeDir` を通さず（`.br`/`.gz` サイドカーの古い内容を
//! 配信しない）、未設定時は本文を一切変えない。

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Request;
use axum::http::header::{HeaderValue, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE, VARY};
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;
use tower::{service_fn, ServiceExt};
use tower_http::services::ServeDir;

/// ハッシュ付き資産の Cache-Control（1 年・immutable）。
const IMMUTABLE: &str = "public, max-age=31536000, immutable";
/// 非ハッシュ資産・index.html・404・SPA フォールバックの Cache-Control（Node 一致）。
const NO_CACHE: &str = "no-cache, no-store, must-revalidate";

/// `index.html` 内の google-site-verification 差し込み位置（`frontend/index.html`・
/// `clients/pwa/index.html` の `<head>` 内）。Vite はこの HTML コメントをビルド後も残す。
pub const SITE_VERIFICATION_PLACEHOLDER: &str = "<!-- GOOGLE_SITE_VERIFICATION -->";

/// 管理画面 SPA の配信プレフィックス。`frontend/vite.config.ts` の `base` と一字一句一致させる
/// こと（ズレると資産 404・deep link 崩壊に直結する）。OAuth コールバック等サーバ側リダイレクト
/// 先の構築にも使う（[`crate::static_files`] 外からは `yuuka_web::ADMIN_PREFIX` で参照）。
pub const ADMIN_PREFIX: &str = "/manage";

/// 管理画面 SPA の旧配信プレフィックス。配下へのアクセスは [`ADMIN_PREFIX`] へ転送する。
const LEGACY_ADMIN_PREFIX: &str = "/admin";

/// `dist_dir`（例 `dist/public`）を管理画面 SPA として [`ADMIN_PREFIX`] 配下に `nest_service` で載せる。
///
/// API ルートは明示登録されており `/manage` はそれと衝突しないため（`yuuka-admin` の API は全て
/// `/api/admin/*`）、この呼び出し順は問わない。ルート `"/"` は本関数では触らない ── PWA
/// （[`mount_pwa`]）が明示ルートとして配信する面であり、[`mount_pwa`] と組み合わせない呼び出し
/// （PWA 未配線）では単に [`top_level_fallback`] の 404 に落ちる。
///
/// 旧共有ログインのパス `GET /login`・`/login/` だけは例外的に `/manage/login` へ互換リダイレクトする
/// （[`legacy_login_redirect`]）。
///
/// `google_site_verification`（`Config::google_site_verification`）を渡すと、管理画面の
/// `index.html`（直接アクセス・SPA フォールバックとも）へ meta を差し込む（[`index_response`]）。
pub fn mount_static<S>(
    router: Router<S>,
    dist_dir: &Path,
    google_site_verification: Option<&str>,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let dist = dist_dir.to_path_buf();
    let meta = site_verification_meta(google_site_verification);
    let admin_service = service_fn(move |req: Request| {
        let dist = dist.clone();
        let meta = meta.clone();
        async move { Ok::<Response, Infallible>(serve_static(&dist, meta.as_deref(), req).await) }
    });
    let dist_for_fallback = dist_dir.to_path_buf();
    router
        .route("/login", get(legacy_login_redirect))
        .route("/login/", get(legacy_login_redirect))
        .route("/device", get(legacy_device_redirect))
        .route("/device/", get(legacy_device_redirect))
        .route(LEGACY_ADMIN_PREFIX, get(legacy_admin_redirect))
        .route("/admin/", get(legacy_admin_redirect))
        .route("/admin/{*rest}", get(legacy_admin_redirect))
        .nest_service(ADMIN_PREFIX, admin_service)
        .fallback_service(service_fn(move |req: Request| {
            let dist = dist_for_fallback.clone();
            async move { Ok::<Response, Infallible>(top_level_fallback(&dist, req).await) }
        }))
}

/// 旧共有ログイン `/login` → `/manage/login` の互換リダイレクト先 URL。
///
/// クエリは**そのまま**引き継ぐ（PWA が付ける `returnTo`・`/device` 由来の値等。値の検証は移動先の
/// 管理画面 SPA が `returnTo` ごとに行う）。移動先は常に固定の `/manage/login` で始まり、`Host` や
/// リクエスト由来の値をパス側へ持ち込まないため、オープンリダイレクトにならない。
fn legacy_login_target(uri: &Uri) -> String {
    admin_target("login", uri)
}

/// 管理画面 SPA 内の `page`（`login`・`device`）へ、クエリをそのまま付けた移動先。
/// パスは固定で、リクエスト由来の値はクエリにしか入らない（オープンリダイレクトにならない）。
fn admin_target(page: &str, uri: &Uri) -> String {
    match uri.query() {
        Some(query) => format!("{ADMIN_PREFIX}/{page}?{query}"),
        None => format!("{ADMIN_PREFIX}/{page}"),
    }
}

/// `GET /login`・`/login/` → `/manage/login`（クエリ保持・307）。恒久化しない（`308`/`301` は
/// ブラウザにキャッシュされ、将来ログインの居場所が変わったときに戻せない）。
async fn legacy_login_redirect(uri: Uri) -> Redirect {
    Redirect::temporary(&legacy_login_target(&uri))
}

/// `GET /device`・`/device/` → `/manage/device`（クエリ保持・307）。端末承認画面は管理画面の
/// 移設で `/manage/device` に移った。移設前のサーバーが返した承認 URL（`?code=` 付き）を
/// 開いた場合や、ブックマークから来た場合のための互換。
async fn legacy_device_redirect(uri: Uri) -> Redirect {
    Redirect::temporary(&admin_target("device", &uri))
}

/// 旧配信先 `/admin...` → `/manage...` の移動先。パスの残り（`/admin` 以降）とクエリをそのまま付ける
/// （`/admin/admin/users` → `/manage/admin/users`）。移動先は常に固定の `/manage` で始まるため、
/// `//host` のようなスキーム相対 URL にはならない（オープンリダイレクトにならない）。
fn legacy_admin_target(uri: &Uri) -> String {
    let rest = uri
        .path()
        .strip_prefix(LEGACY_ADMIN_PREFIX)
        .filter(|rest| !rest.is_empty())
        .unwrap_or("/");
    match uri.query() {
        Some(query) => format!("{ADMIN_PREFIX}{rest}?{query}"),
        None => format!("{ADMIN_PREFIX}{rest}"),
    }
}

/// `GET /admin`・`/admin/...` → `/manage...`（クエリ保持・307）。[`legacy_login_redirect`] と同じ
/// 理由で恒久リダイレクトにはしない。
async fn legacy_admin_redirect(uri: Uri) -> Redirect {
    Redirect::temporary(&legacy_admin_target(&uri))
}

/// `/manage` にマッチしなかった全リクエストの最終フォールバック（`"/"` を含む ── PWA が未配線
/// （[`mount_pwa`] 未呼び出し）の場合はここへ落ちる）。
///
/// `/api/*` は（`/manage` 配下同様）明示 JSON 404 を維持する（B6 parity・管理画面移設の前後で
/// API 未実装 404 の挙動が変わらないように）。それ以外は真の 404（`dist/404.html`）を返し、
/// 管理画面 SPA を呑み込まない（旧実装は未知パスを何でも index.html(200) にフォールバックしていたが、
/// それは 管理画面分離前の名残であり、PWA 領域（issue #33）を誤って管理画面が横取りしてしまう）。
async fn top_level_fallback(dist: &Path, req: Request) -> Response {
    let path = req.uri().path().to_owned();
    if path.starts_with("/api/") {
        return api_not_found();
    }
    let mut resp = file_response(
        &dist.join("404.html"),
        StatusCode::NOT_FOUND,
        "404 Not Found",
    )
    .await;
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(NO_CACHE));
    resp
}

/// Node `serveStaticFile` の写像: `ServeDir` で配信し、未存在は拡張子で分岐、最後に Cache-Control。
///
/// `index.html`（`/manage`・`/manage/`・`/manage/index.html`）と SPA フォールバックは
/// [`index_response`] で読み直して meta を差し込む（`ServeDir` の precompressed を使わない）。
async fn serve_static(dist: &Path, meta: Option<&str>, req: Request) -> Response {
    let path = req.uri().path().to_owned();

    // **B6**: 未登録の `/api/*` は SPA フォールバック（index.html 200）に落とさず、明示 JSON 404 を返す
    // （Node `server.ts:339` パリティ）。登録済み API ルートは axum が先にマッチするため、ここへ到達する
    // `/api/*` は未実装/未登録パスのみ。これを index.html(200) で握り潰すと、フロント `client.ts` が
    // JSON パース失敗 → `res.ok=true` で「空の成功」に誤変換し、未実装機能が沈黙して壊れる。全メソッド対象。
    if path.starts_with("/api/") {
        return api_not_found();
    }

    // `nest_service` がプレフィックスを剥がすため `/manage`・`/manage/` はここでは `/` になる。
    // GET/HEAD 以外は従来どおり ServeDir（405）に任せる。
    let is_index = matches!(path.as_str(), "" | "/" | "/index.html");
    if is_index && matches!(*req.method(), Method::GET | Method::HEAD) {
        let mut resp = index_response(dist, meta).await;
        resp.headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static(NO_CACHE));
        return resp;
    }

    let served = serve_files(dist, req).await;

    // 未存在（404）の分岐: 拡張子なし → index.html(200・SPA)、拡張子あり → 404.html(404)。
    let mut resp = if served.status() == StatusCode::NOT_FOUND {
        if Path::new(&path).extension().is_some() {
            file_response(
                &dist.join("404.html"),
                StatusCode::NOT_FOUND,
                "404 Not Found",
            )
            .await
        } else {
            index_response(dist, meta).await
        }
    } else {
        served
    };

    // Cache-Control: 200 かつハッシュ資産のみ immutable、他（非ハッシュ 200・404 等）は no-cache。
    let cache = if resp.status() == StatusCode::OK && is_hashed_asset(&path) {
        IMMUTABLE
    } else {
        NO_CACHE
    };
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    resp
}

/// `dir` の実ファイルを返す（MIME・Range・ルート外への参照の拒否は `ServeDir`）。`.br`/`.gz` が隣にあれば、
/// 受け取れる相手にはそれを返す。同じ URL で中身が分かれるので、途中のキャッシュが別の相手に渡さないよう
/// `Vary` を付ける（`ServeDir` は付けない）。
async fn serve_files(dir: &Path, req: Request) -> Response {
    let serve = ServeDir::new(dir).precompressed_br().precompressed_gzip();
    let mut resp = match serve.oneshot(req).await {
        Ok(resp) => resp.into_response(),
        Err(never) => match never {},
    };
    resp.headers_mut()
        .insert(VARY, HeaderValue::from_static("accept-encoding"));
    resp
}

/// 未登録 `/api/*` 向けの JSON 404（Node `server.ts` の `{success:false,message:…}` と一致）。
/// 共通セキュリティヘッダは [`crate::apply_common_layers`] が全応答へ付与する。
fn api_not_found() -> Response {
    let mut resp = Response::new(Body::from(
        r#"{"success":false,"message":"APIエンドポイントが見つかりません。"}"#,
    ));
    *resp.status_mut() = StatusCode::NOT_FOUND;
    resp.headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    resp
}

/// ファイルを読んで `text/html` 応答を作る（読めなければ `fallback` テキストを本文にする）。
async fn file_response(path: &Path, status: StatusCode, fallback: &str) -> Response {
    let body = match tokio::fs::read(path).await {
        Ok(bytes) => Body::from(bytes),
        Err(_) => Body::from(fallback.to_owned()),
    };
    let mut resp = Response::new(body);
    *resp.status_mut() = status;
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    resp
}

/// `dist/index.html` を読み、google-site-verification meta を差し込んだ `text/html` 200 応答を作る
/// （旧 `src/server.ts` の index.html 分岐）。読めなければ従来どおり空本文の 200。
async fn index_response(dist: &Path, meta: Option<&str>) -> Response {
    let body = match tokio::fs::read(dist.join("index.html")).await {
        Ok(bytes) => Body::from(inject_site_verification(bytes, meta)),
        Err(_) => Body::empty(),
    };
    let mut resp = Response::new(body);
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    resp
}

/// 設定値から差し込む meta タグを作る（未設定・空白のみは `None`）。値は HTML 属性として
/// エスケープする（旧実装は無加工で連結していたが、`"` や `<` を含む値で HTML を壊さないため）。
fn site_verification_meta(value: Option<&str>) -> Option<Arc<str>> {
    let value = value.map(str::trim).filter(|v| !v.is_empty())?;
    Some(
        format!(
            r#"<meta name="google-site-verification" content="{}" />"#,
            escape_html_attr(value)
        )
        .into(),
    )
}

/// HTML 属性値（引用符で囲む）向けのエスケープ。
#[must_use]
pub fn escape_html_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// プレースホルダー（最初の 1 個・旧 `String.prototype.replace` と同じ）を meta に置換する。
/// `meta` が `None`・プレースホルダーが無い・UTF-8 でない場合は元のバイト列をそのまま返す
/// （未設定時に HTML を変えない）。
fn inject_site_verification(bytes: Vec<u8>, meta: Option<&str>) -> Vec<u8> {
    let Some(meta) = meta else {
        return bytes;
    };
    match String::from_utf8(bytes) {
        Ok(html) if html.contains(SITE_VERIFICATION_PLACEHOLDER) => html
            .replacen(SITE_VERIFICATION_PLACEHOLDER, meta, 1)
            .into_bytes(),
        Ok(html) => html.into_bytes(),
        Err(err) => err.into_bytes(),
    }
}

/// Vite が出力名に付けるハッシュの長さ（`[hash]` の既定）。
const ASSET_HASH_LEN: usize = 8;

/// Vite の出力名 `<名前>-<ハッシュ>.<拡張子>` か（`/assets/` 配下だけ）。中身が変われば名前も変わるので、
/// 長期キャッシュを付けてよい。`wasm` は PWA の音声チャットが読む onnxruntime-web 本体（25 MB 級）。
///
/// 名前の側に `-` や `.` が入り（`ort-wasm-simd-threaded.asyncify-BJtBjfiH.wasm`）、ハッシュにも `-` と `_` が
/// 入るので、区切りの `-` は探さず、末尾の [`ASSET_HASH_LEN`] 文字とその直前で見分ける。
///
/// 大文字も数字も無いもの（`foo-language.js`）は、ただの単語とみなす。中身が変わっても名前が変わらない
/// ファイルに付けると、古い中身が 1 年残るため。本物のハッシュがこうなるのは約 0.1% で、そのときは
/// 毎回取り直すだけで済む。
fn is_hashed_asset(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/assets/") else {
        return false;
    };
    let name = rest.rsplit('/').next().unwrap_or(rest);
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if !matches!(
        ext,
        "js" | "css" | "woff" | "woff2" | "png" | "jpg" | "jpeg" | "svg" | "webp" | "wasm"
    ) {
        return false;
    }
    let Some((prefix, hash)) = stem
        .len()
        .checked_sub(ASSET_HASH_LEN)
        .and_then(|at| stem.split_at_checked(at))
    else {
        return false;
    };
    prefix.ends_with('-')
        && hash
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && hash
            .bytes()
            .any(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// PWA のシェルを返すパス。`clients/pwa/src/routes.ts` の画面とすべて一致させる（漏れると、その画面を
/// 直接開くか再読み込みしたときに 404 になる）。食い違いは PWA のテスト `routes.test.ts` が見つける。
const PWA_SHELL_ROUTES: [&str; 10] = [
    "/",
    "/chat",
    "/chat/archive",
    "/voice",
    "/todo",
    "/calendar",
    "/finance",
    "/timeline",
    "/notes",
    "/settings",
];

/// PWA（`clients/pwa`）の SPA を、Node `serveStaticFile` の PWA 分岐と同じ URL 面に登録する
/// （issue #33: Rust に `/api/client/*` は移植したが、PWA 自体を配信するルートが無いと
/// ブラウザから開けない）。
///
/// Node が明示許可する面だけを再現し、それ以外（`/manage`・`/login`・未登録の `/api/*` 等）には
/// 一切踏み込まない:
/// - **シェルルート**（[`PWA_SHELL_ROUTES`]・Vue Router のクライアントサイドルート）→
///   `index.html`（`no-cache, no-store, must-revalidate`）
/// - **固定静的パス**: `/manifest.webmanifest`・`/sw.js`・`/icons/app-icon.svg`（いずれも
///   `no-cache`。`sw.js` は Service Worker の更新検知のため特に必須・PR #67 の
///   ネットワーク優先 SW と整合）
/// - **ハッシュ資産**: `/assets/*` → [`is_hashed_asset`] 判定で `immutable` 長期キャッシュ、
///   それ以外・未存在は `no-cache`/404
/// - **Android アプリ**: `/android/agent-desk.apk`・`/android/version.json`（`pwa_dist/android/` 配下。
///   本番デプロイ（`deploy/prod/deploy-develop.sh`）が生成。無ければ 404。PWA の設定画面と管理画面の端末ページからダウンロードする）
///
/// 本関数は**明示 `route`/`nest_service` のみ**を積み、[`mount_static`]（admin SPA・
/// `fallback_service` ベース）とは独立に同一ルータへ組み合わせられる: axum は明示ルートを
/// `fallback_service` より必ず優先するため、登録順に関わらず PWA が上記の固定パス群だけを
/// 横取りし、`/manage` を含む残りは admin 側の fallback へ従来どおり落ちる。
///
/// `google_site_verification` を渡すとシェル（`/` を含む）の `index.html` へ meta を差し込む。
/// Google のサイト所有権確認はトップ `/` を見に行くため、こちらが本命の差し込み先。
pub fn mount_pwa<S>(
    router: Router<S>,
    pwa_dist: &Path,
    google_site_verification: Option<&str>,
) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let dist = pwa_dist.to_path_buf();
    let meta = site_verification_meta(google_site_verification);

    let mut router = router;
    for path in PWA_SHELL_ROUTES {
        let shell_dist = dist.clone();
        let shell_meta = meta.clone();
        router = router.route(
            path,
            get(move || pwa_index(shell_dist.clone(), shell_meta.clone())),
        );
    }

    let manifest_dist = dist.clone();
    let sw_dist = dist.clone();
    let icon_dist = dist.clone();
    // `nest_service("/assets", ..)` はプレフィックスを剥がして渡す（例: `/assets/app-x.js` →
    // `/app-x.js`）ため、配信ルートは `dist` 直下ではなく `dist/assets` にする必要がある。
    let assets_dist = dist.join("assets");
    let android_dist = dist.join("android");
    router
        .route(
            "/manifest.webmanifest",
            get(move || {
                pwa_file(
                    manifest_dist.clone(),
                    "manifest.webmanifest",
                    "application/manifest+json; charset=utf-8",
                )
            }),
        )
        .route(
            "/sw.js",
            get(move || {
                pwa_file(
                    sw_dist.clone(),
                    "sw.js",
                    "application/javascript; charset=utf-8",
                )
            }),
        )
        .route(
            "/icons/app-icon.svg",
            get(move || pwa_file(icon_dist.clone(), "icons/app-icon.svg", "image/svg+xml")),
        )
        .nest_service(
            "/assets",
            service_fn(move |req: Request| {
                let dist = assets_dist.clone();
                async move { Ok::<Response, Infallible>(serve_pwa_assets(&dist, req).await) }
            }),
        )
        .nest_service(
            "/android",
            service_fn(move |req: Request| {
                let dist = android_dist.clone();
                async move { Ok::<Response, Infallible>(serve_android(&dist, req).await) }
            }),
        )
}

/// PWA シェル（`index.html`・meta 差し込み済み）を返す。SPA シェルは常に最新を取得させるため
/// `no-cache` 固定。
async fn pwa_index(dist: PathBuf, meta: Option<Arc<str>>) -> Response {
    let mut resp = index_response(&dist, meta.as_deref()).await;
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(NO_CACHE));
    resp
}

/// PWA の固定静的ファイル（manifest/sw.js/icon）を `no-cache` で返す。読めなければ 404。
async fn pwa_file(dist: PathBuf, rel: &'static str, content_type: &'static str) -> Response {
    match tokio::fs::read(dist.join(rel)).await {
        Ok(bytes) => {
            let mut resp = Response::new(Body::from(bytes));
            *resp.status_mut() = StatusCode::OK;
            resp.headers_mut()
                .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
            resp.headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static(NO_CACHE));
            resp
        }
        Err(_) => {
            let mut resp = Response::new(Body::from("404 Not Found"));
            *resp.status_mut() = StatusCode::NOT_FOUND;
            resp
        }
    }
}

/// PWA 側の `/assets/*` を配信する（[`is_hashed_asset`] 判定でハッシュ資産のみ immutable）。
///
/// `nest_service("/assets", ..)` はプレフィックスを剥がして渡すため、判定用に `/assets` を
/// 付け直してから [`is_hashed_asset`] へ渡す。
async fn serve_pwa_assets(dist: &Path, req: Request) -> Response {
    let full_path = format!("/assets{}", req.uri().path());
    let mut resp = serve_files(dist, req).await;
    let cache = if resp.status() == StatusCode::OK && is_hashed_asset(&full_path) {
        IMMUTABLE
    } else {
        NO_CACHE
    };
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    resp
}

/// 音声モデルの配信パス（PWA の音声チャットが端末内で動かす Irodori-TTS の ONNX 一式）。
pub const TTS_MODELS_PREFIX: &str = "/tts-models";

/// 音声モデルを `dir`（例: `data/tts-models`）から [`TTS_MODELS_PREFIX`] 配下に配信する。
///
/// モデルは `dir/<version>/…` に置き、差し替えるときはバージョン（フォルダ名）を変える運用なので、
/// `manifest.json`（ファイル一覧とサイズ）以外は `immutable` で長期キャッシュさせる。モデルは
/// 公開済みの重み（MIT）の変換物なのでログインは要求しない。PWA はこれを OPFS に保存して使う
/// （Service Worker の Cache Storage には入れない・`clients/pwa/public/sw.js`）。
pub fn mount_tts_models<S>(router: Router<S>, dir: &Path) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let dir = dir.to_path_buf();
    router.nest_service(
        TTS_MODELS_PREFIX,
        service_fn(move |req: Request| {
            let dir = dir.clone();
            async move { Ok::<Response, Infallible>(serve_tts_models(&dir, req).await) }
        }),
    )
}

async fn serve_tts_models(dir: &Path, req: Request) -> Response {
    let is_manifest = req.uri().path().ends_with("/manifest.json");
    let mut resp = match ServeDir::new(dir).oneshot(req).await {
        Ok(resp) => resp.into_response(),
        Err(never) => match never {},
    };
    let cache = if resp.status() == StatusCode::OK && !is_manifest {
        IMMUTABLE
    } else {
        NO_CACHE
    };
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    resp
}

/// Android アプリの APK ファイル名。PWA の設定画面のダウンロードボタンが指す。
const ANDROID_APK: &str = "agent-desk.apk";
/// APK のメタデータ（`versionName`・`versionCode`・`size`）。PWA はこれの有無でボタンを出し分ける。
const ANDROID_VERSION_JSON: &str = "version.json";

/// `/android/*` を配信する。許可するのは [`ANDROID_APK`] と [`ANDROID_VERSION_JSON`] の 2 ファイルのみ
/// （それ以外・未ビルドは 404）。APK は `ServeDir` 経由で Range（再開ダウンロード）に対応し、
/// ブラウザがインストーラとして扱えるよう MIME と `Content-Disposition: attachment` を明示する。
/// 再ビルドで中身が変わるため常に `no-cache`。
async fn serve_android(dist: &Path, req: Request) -> Response {
    let name = req.uri().path().trim_start_matches('/').to_owned();
    let content_type = match name.as_str() {
        ANDROID_APK => "application/vnd.android.package-archive",
        ANDROID_VERSION_JSON => "application/json; charset=utf-8",
        _ => {
            let mut resp = Response::new(Body::from("404 Not Found"));
            *resp.status_mut() = StatusCode::NOT_FOUND;
            return resp;
        }
    };
    let served = match ServeDir::new(dist).oneshot(req).await {
        Ok(resp) => resp.into_response(),
        Err(never) => match never {},
    };
    let mut resp = served;
    if resp.status().is_success() {
        resp.headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
        if name == ANDROID_APK {
            resp.headers_mut().insert(
                CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"agent-desk.apk\""),
            );
        }
    }
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static(NO_CACHE));
    resp
}

#[cfg(test)]
mod tests {
    use super::{is_hashed_asset, mount_static};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use axum::Router;
    use std::fs;
    use tower::ServiceExt;

    /// index.html / 404.html / manifest.json ＋ ハッシュ資産 2 種（8 文字/6 文字）を持つ dist を作る。
    fn dist() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tmp");
        fs::write(dir.path().join("index.html"), "<html>SPA-SHELL</html>").expect("index");
        fs::write(dir.path().join("404.html"), "<html>NOT-FOUND</html>").expect("404");
        fs::write(dir.path().join("manifest.json"), "{}").expect("manifest");
        fs::create_dir_all(dir.path().join("assets")).expect("assets dir");
        // 実 Vite 相当の 8 文字ハッシュ。
        fs::write(dir.path().join("assets/app-BIDAdKj3.js"), "console.log(1)").expect("hashed");
        // 6 文字（ハッシュの長さに足りない）。
        fs::write(dir.path().join("assets/app-abc123.js"), "console.log(2)").expect("short");
        dir
    }

    fn app(dir: &std::path::Path) -> Router {
        mount_static(
            Router::new().route("/api/me", get(|| async { "me" })),
            dir,
            None,
        )
    }

    async fn get_resp(dir: &std::path::Path, uri: &str) -> axum::response::Response {
        app(dir)
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    fn cache_control(resp: &axum::response::Response) -> Option<String> {
        resp.headers()
            .get("cache-control")
            .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
    }

    #[test]
    fn hashed_asset_is_judged_by_the_trailing_hash() {
        for name in [
            "app-BIDAdKj3.js",
            "ort-wasm-simd-threaded.asyncify-BJtBjfiH.wasm",
            "ChatMessageItem.vue_vue_type_script_setup_true_lang-Dq3xYz1a.js",
            // ハッシュ自体に `-` と `_` が入ることがある。
            "index-a-B_c1-d.css",
        ] {
            assert!(is_hashed_asset(&format!("/assets/{name}")), "{name}");
        }
        for name in [
            "foo-bar.js",
            "foo-language.js",
            "foo-my-panel.js",
            "app-abc123.js",
            "BIDAdKj3.js",
            "app-BIDAdKj3.html",
            "app-BIDAdKj3",
            "app-ハッシュABCD.js",
        ] {
            assert!(!is_hashed_asset(&format!("/assets/{name}")), "{name}");
        }
        assert!(!is_hashed_asset("/icons/app-BIDAdKj3.svg"));
    }

    #[tokio::test]
    async fn hashed_asset_gets_immutable_cache() {
        let dir = dist();
        let resp = get_resp(dir.path(), "/manage/assets/app-BIDAdKj3.js").await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            cache_control(&resp).as_deref(),
            Some("public, max-age=31536000, immutable")
        );
    }

    #[tokio::test]
    async fn short_hash_asset_is_not_immutable() {
        let dir = dist();
        let resp = get_resp(dir.path(), "/manage/assets/app-abc123.js").await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            cache_control(&resp).as_deref(),
            Some("no-cache, no-store, must-revalidate")
        );
    }

    #[tokio::test]
    async fn missing_asset_is_404_not_immutable() {
        // M-3(a): /assets の未存在は 404 で、immutable を付けない。
        let dir = dist();
        let resp = get_resp(dir.path(), "/manage/assets/missing-BIDAdKj3.js").await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            cache_control(&resp).as_deref(),
            Some("no-cache, no-store, must-revalidate")
        );
    }

    #[tokio::test]
    async fn index_html_and_manifest_are_no_cache() {
        // M-3(b): 非ハッシュ資産は no-cache（古い SPA シェル残留＝白画面の防止）。
        let dir = dist();
        for uri in [
            "/manage/index.html",
            "/manage/manifest.json",
            "/manage",
            "/manage/",
        ] {
            let resp = get_resp(dir.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::OK, "uri={uri}");
            assert_eq!(
                cache_control(&resp).as_deref(),
                Some("no-cache, no-store, must-revalidate"),
                "uri={uri}"
            );
        }
    }

    #[tokio::test]
    async fn extensionless_unknown_falls_back_to_index_html() {
        // /manage 配下の拡張子なし未知パスは index.html を 200 で返す（SPA ルーティング・deep link）。
        let dir = dist();
        let resp = get_resp(dir.path(), "/manage/dashboard/tasks").await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            cache_control(&resp).as_deref(),
            Some("no-cache, no-store, must-revalidate")
        );
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        assert!(String::from_utf8_lossy(&bytes).contains("SPA-SHELL"));
    }

    #[tokio::test]
    async fn extension_unknown_returns_404_not_index() {
        // M-3(c): 拡張子付きの未存在は index.html を返さず 404（SW 更新・欠落検知を壊さない）。
        let dir = dist();
        for uri in [
            "/manage/old-removed.js",
            "/manage/sw-missing.js",
            "/manage/style.css",
        ] {
            let resp = get_resp(dir.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "uri={uri}");
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap();
            let text = String::from_utf8_lossy(&bytes);
            assert!(text.contains("NOT-FOUND"), "uri={uri} body={text}");
            assert!(
                !text.contains("SPA-SHELL"),
                "uri={uri} 404 が index を返している"
            );
        }
    }

    #[tokio::test]
    async fn path_outside_admin_is_404_not_admin_shell() {
        // #34/#74: 管理画面移設後は "/manage" 以外の未知パスを管理画面 index.html で呑み込まない
        // （旧実装はどんな未知パスも SPA にフォールバックし、PWA 領域〔issue #33〕を横取りしていた）。
        // "/" もこの対象 ── `mount_static` 単独（PWA 未配線）では [`super::mount_pwa`] が無いため
        // 暫定リダイレクトはもう存在せず、他の未登録パスと同じく 404 に落ちる
        // （PWA を配線した本番構成では [`super::mount_pwa`] が先に "/" を明示ルートとして横取りする・
        // `pwa_tests::shell_routes_serve_pwa_index_no_cache` 参照）。
        let dir = dist();
        for uri in ["/", "/dashboard/tasks"] {
            let resp = get_resp(dir.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "uri={uri}");
            let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap();
            assert!(
                !String::from_utf8_lossy(&bytes).contains("SPA-SHELL"),
                "uri={uri}"
            );
        }
    }

    fn location(resp: &axum::response::Response) -> Option<String> {
        resp.headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    }

    #[tokio::test]
    async fn legacy_login_redirects_to_admin_login_preserving_query() {
        // 旧共有ログイン `/login`（PWA・ブックマーク）は `/manage/login` へ。`returnTo` 等のクエリは
        // 一字一句そのまま引き継ぐ（PWA は `returnTo=%2Ftodo` を付けてくる）。
        let dir = dist();
        for (uri, expected) in [
            ("/login", "/manage/login"),
            ("/login/", "/manage/login"),
            ("/login?", "/manage/login?"),
            ("/login?returnTo=%2Ftodo", "/manage/login?returnTo=%2Ftodo"),
            (
                "/login?returnTo=%2Fchat%3Ffrom%3Dchat%23latest&x=1",
                "/manage/login?returnTo=%2Fchat%3Ffrom%3Dchat%23latest&x=1",
            ),
        ] {
            let resp = get_resp(dir.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT, "uri={uri}");
            assert_eq!(location(&resp).as_deref(), Some(expected), "uri={uri}");
        }
    }

    #[tokio::test]
    async fn legacy_device_redirects_to_admin_device_preserving_code() {
        // 端末承認画面は `/manage/device`。旧 URL `/device?code=…` はクエリごと転送する。
        let dir = dist();
        for (uri, expected) in [
            ("/device", "/manage/device"),
            ("/device/", "/manage/device"),
            ("/device?code=WDJB-MJHT", "/manage/device?code=WDJB-MJHT"),
            (
                "/device?code=//evil.example",
                "/manage/device?code=//evil.example",
            ),
        ] {
            let resp = get_resp(dir.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT, "uri={uri}");
            assert_eq!(location(&resp).as_deref(), Some(expected), "uri={uri}");
        }
    }

    #[tokio::test]
    async fn legacy_admin_prefix_redirects_to_manage_preserving_path_and_query() {
        // 旧配信先 `/admin...`（ブックマーク・旧 Android アプリ・発行済みの承認 URL）は `/manage...` へ。
        let dir = dist();
        for (uri, expected) in [
            ("/admin", "/manage/"),
            ("/admin/", "/manage/"),
            ("/admin?x=1", "/manage/?x=1"),
            (
                "/admin/login?returnTo=%2Ftodo",
                "/manage/login?returnTo=%2Ftodo",
            ),
            (
                "/admin/device?code=WDJB-MJHT",
                "/manage/device?code=WDJB-MJHT",
            ),
            ("/admin/admin", "/manage/admin"),
            ("/admin/admin/users", "/manage/admin/users"),
            (
                "/admin/account/profile?discord=linked",
                "/manage/account/profile?discord=linked",
            ),
            ("/admin//evil.example", "/manage//evil.example"),
        ] {
            let resp = get_resp(dir.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT, "uri={uri}");
            assert_eq!(location(&resp).as_deref(), Some(expected), "uri={uri}");
        }
        // 似た名前のパスは転送しない。
        for uri in ["/administrator", "/admins/x"] {
            let resp = get_resp(dir.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "uri={uri}");
        }
    }

    #[tokio::test]
    async fn legacy_login_redirect_never_leaves_the_admin_login_path() {
        // オープンリダイレクトにならない: 移動先は常に `/manage/login` 固定始まり。ホスト差し替え風の
        // クエリ（`//evil.example`・`https://…`）もクエリ内に留まりパス側へは出ない。
        let dir = dist();
        for uri in [
            "/login?returnTo=//evil.example",
            "/login?returnTo=https://evil.example/",
            "/login?//evil.example",
            "/login?@evil.example",
        ] {
            let resp = get_resp(dir.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT, "uri={uri}");
            let loc = location(&resp).expect("location");
            assert!(loc.starts_with("/manage/login"), "uri={uri} loc={loc}");
            assert!(!loc.starts_with("//"), "uri={uri} loc={loc}");
            let path = loc.split('?').next().unwrap_or_default();
            assert_eq!(path, "/manage/login", "uri={uri} loc={loc}");
        }
    }

    #[tokio::test]
    async fn legacy_login_redirect_is_get_only_and_leaves_other_unknown_paths_404() {
        let dir = dist();
        // HEAD は GET と同じ（axum の `get()` が自動で処理する）。
        let head = app(dir.path())
            .oneshot(
                Request::builder()
                    .method("HEAD")
                    .uri("/login?returnTo=%2Ftodo")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(head.status(), StatusCode::TEMPORARY_REDIRECT);
        // POST は 405（`/api/login` はこの面ではない）。
        let post = app(dir.path())
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
        // `/login` 配下の他パス・類似パスは互換対象外（従来どおり 404）。
        for uri in ["/login/extra", "/loginx", "/logout"] {
            let resp = get_resp(dir.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "uri={uri}");
        }
    }

    #[tokio::test]
    async fn api_route_is_not_shadowed_by_static() {
        let dir = dist();
        let resp = get_resp(dir.path(), "/api/me").await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(&bytes[..], b"me");
    }

    #[tokio::test]
    async fn unregistered_api_path_returns_json_404_not_index_html() {
        // B6: 未登録 /api/* は index.html(200) ではなく明示 JSON 404 を返す（SPA 握り潰し防止）。
        let dir = dist();
        let resp = get_resp(dir.path(), "/api/does-not-exist").await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            resp.headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("application/json")
        );
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("\"success\":false"), "body={text}");
        assert!(
            text.contains("APIエンドポイントが見つかりません"),
            "body={text}"
        );
        assert!(
            !text.contains("SPA-SHELL"),
            "API 404 が index を返している: {text}"
        );
    }
}

#[cfg(test)]
mod pwa_tests {
    use super::{mount_pwa, mount_static, PWA_SHELL_ROUTES};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use axum::Router;
    use std::fs;
    use tower::ServiceExt;

    /// PWA dist（index.html + manifest + sw.js + icon + assets）。
    fn pwa_dist() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tmp");
        fs::write(dir.path().join("index.html"), "<html>PWA-SHELL</html>").expect("index");
        fs::write(dir.path().join("manifest.webmanifest"), "{}").expect("manifest");
        fs::write(dir.path().join("sw.js"), "// sw").expect("sw");
        fs::create_dir_all(dir.path().join("icons")).expect("icons dir");
        fs::write(dir.path().join("icons/app-icon.svg"), "<svg/>").expect("icon");
        fs::create_dir_all(dir.path().join("assets")).expect("assets dir");
        fs::write(dir.path().join("assets/app-BIDAdKj3.js"), "console.log(1)").expect("hashed");
        dir
    }

    /// admin dist（`mount_static` の fallback 用・PWA と共存できることを確認するため）。
    fn admin_dist() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tmp");
        fs::write(dir.path().join("index.html"), "<html>ADMIN-SHELL</html>").expect("index");
        fs::write(dir.path().join("404.html"), "<html>NOT-FOUND</html>").expect("404");
        dir
    }

    fn cache_control(resp: &axum::response::Response) -> Option<String> {
        resp.headers()
            .get("cache-control")
            .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
    }

    async fn body_text(resp: axum::response::Response) -> String {
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// PWA + admin fallback + 明示 API ルートを同一ルータへ組み合わせたアプリ（実運用の配線を模す）。
    fn app(pwa_dir: &std::path::Path, admin_dir: &std::path::Path) -> Router {
        let router = Router::new().route("/api/me", get(|| async { "me" }));
        let router = mount_pwa(router, pwa_dir, None);
        mount_static(router, admin_dir, None)
    }

    async fn get_resp(
        pwa_dir: &std::path::Path,
        admin_dir: &std::path::Path,
        uri: &str,
    ) -> axum::response::Response {
        app(pwa_dir, admin_dir)
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn shell_routes_serve_pwa_index_no_cache() {
        let pwa = pwa_dist();
        let admin = admin_dist();
        for uri in PWA_SHELL_ROUTES {
            let resp = get_resp(pwa.path(), admin.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::OK, "uri={uri}");
            assert_eq!(
                cache_control(&resp).as_deref(),
                Some("no-cache, no-store, must-revalidate"),
                "uri={uri}"
            );
            let text = body_text(resp).await;
            assert!(text.contains("PWA-SHELL"), "uri={uri} body={text}");
        }
        // 一覧に無いパスは、画面の下の階層でも PWA が横取りしない。
        let unlisted = get_resp(pwa.path(), admin.path(), "/chat/unknown").await;
        assert_eq!(unlisted.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn manifest_and_sw_are_no_cache_with_correct_content_type() {
        let pwa = pwa_dist();
        let admin = admin_dist();

        let manifest = get_resp(pwa.path(), admin.path(), "/manifest.webmanifest").await;
        assert_eq!(manifest.status(), StatusCode::OK);
        assert_eq!(
            manifest
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("application/manifest+json; charset=utf-8")
        );
        assert_eq!(
            cache_control(&manifest).as_deref(),
            Some("no-cache, no-store, must-revalidate")
        );

        let sw = get_resp(pwa.path(), admin.path(), "/sw.js").await;
        assert_eq!(sw.status(), StatusCode::OK);
        assert_eq!(
            cache_control(&sw).as_deref(),
            Some("no-cache, no-store, must-revalidate"),
            "sw.js は必ず no-cache（更新検知を壊さない）"
        );
    }

    #[tokio::test]
    async fn pwa_assets_hashed_files_are_immutable() {
        let pwa = pwa_dist();
        let admin = admin_dist();
        // 音声の WASM（25 MB）。Service Worker は扱わず、ブラウザの HTTP キャッシュだけが頼り。
        let wasm = "assets/ort-wasm-simd-threaded.asyncify-BJtBjfiH.wasm";
        fs::write(pwa.path().join(wasm), "\0asm").expect("wasm");
        for uri in ["/assets/app-BIDAdKj3.js", &format!("/{wasm}")] {
            let resp = get_resp(pwa.path(), admin.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::OK, "uri={uri}");
            assert_eq!(
                cache_control(&resp).as_deref(),
                Some("public, max-age=31536000, immutable"),
                "uri={uri}"
            );
        }
    }

    #[tokio::test]
    async fn pwa_assets_are_served_precompressed_when_accepted() {
        let pwa = pwa_dist();
        let admin = admin_dist();
        fs::write(pwa.path().join("assets/app-BIDAdKj3.js.br"), "BR").expect("br");
        fs::write(pwa.path().join("assets/app-BIDAdKj3.js.gz"), "GZ").expect("gz");
        for (accept, encoding, body) in [
            ("gzip, deflate, br", Some("br"), "BR"),
            ("gzip", Some("gzip"), "GZ"),
            ("identity", None, "console.log(1)"),
        ] {
            let req = Request::builder()
                .uri("/assets/app-BIDAdKj3.js")
                .header("accept-encoding", accept)
                .body(Body::empty())
                .unwrap();
            let resp = app(pwa.path(), admin.path()).oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "{accept}");
            let header = |name: &str| resp.headers().get(name).and_then(|v| v.to_str().ok());
            assert_eq!(header("content-encoding"), encoding, "{accept}");
            assert_eq!(header("vary"), Some("accept-encoding"), "{accept}");
            assert_eq!(
                cache_control(&resp).as_deref(),
                Some("public, max-age=31536000, immutable"),
                "{accept}"
            );
            assert_eq!(body_text(resp).await, body, "{accept}");
        }
    }

    #[tokio::test]
    async fn admin_and_api_routes_are_not_shadowed_by_pwa() {
        // /manage* は PWA のシェルルートに含まれないため、従来どおり admin 側の fallback（index.html）
        // へ落ちる。/api/me も明示ルートとして生き続ける（PWA が横取りしない）。
        let pwa = pwa_dist();
        let admin = admin_dist();

        let admin_resp = get_resp(pwa.path(), admin.path(), "/manage").await;
        assert_eq!(admin_resp.status(), StatusCode::OK);
        let admin_text = body_text(admin_resp).await;
        assert!(admin_text.contains("ADMIN-SHELL"), "body={admin_text}");

        let api_resp = get_resp(pwa.path(), admin.path(), "/api/me").await;
        assert_eq!(api_resp.status(), StatusCode::OK);
        assert_eq!(body_text(api_resp).await, "me");
    }

    #[tokio::test]
    async fn tts_models_are_immutable_except_manifest() {
        let models = tempfile::tempdir().expect("tmp");
        fs::create_dir_all(models.path().join("v1")).expect("version dir");
        fs::write(models.path().join("v1/manifest.json"), "{}").expect("manifest");
        fs::write(models.path().join("v1/dit_step.onnx"), "onnx").expect("model");
        let app = super::mount_tts_models(Router::new(), models.path());
        let get = |uri: &'static str| {
            app.clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        };

        let model = get("/tts-models/v1/dit_step.onnx").await.unwrap();
        assert_eq!(model.status(), StatusCode::OK);
        assert_eq!(
            cache_control(&model).as_deref(),
            Some("public, max-age=31536000, immutable")
        );
        assert_eq!(body_text(model).await, "onnx");

        let manifest = get("/tts-models/v1/manifest.json").await.unwrap();
        assert_eq!(manifest.status(), StatusCode::OK);
        assert_eq!(
            cache_control(&manifest).as_deref(),
            Some("no-cache, no-store, must-revalidate")
        );

        let missing = get("/tts-models/v1/missing.onnx").await.unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            cache_control(&missing).as_deref(),
            Some("no-cache, no-store, must-revalidate")
        );
    }

    #[tokio::test]
    async fn android_apk_and_version_are_served_as_downloads() {
        let pwa = pwa_dist();
        let admin = admin_dist();
        fs::create_dir_all(pwa.path().join("android")).expect("android dir");
        fs::write(pwa.path().join("android/agent-desk.apk"), "PK-APK").expect("apk");
        fs::write(
            pwa.path().join("android/version.json"),
            r#"{"versionName":"0.1.0"}"#,
        )
        .expect("version");
        fs::write(pwa.path().join("android/secret.txt"), "nope").expect("other");

        let apk = get_resp(pwa.path(), admin.path(), "/android/agent-desk.apk").await;
        assert_eq!(apk.status(), StatusCode::OK);
        assert_eq!(
            apk.headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some("application/vnd.android.package-archive")
        );
        assert_eq!(
            apk.headers()
                .get("content-disposition")
                .and_then(|v| v.to_str().ok()),
            Some("attachment; filename=\"agent-desk.apk\"")
        );
        assert_eq!(
            cache_control(&apk).as_deref(),
            Some("no-cache, no-store, must-revalidate")
        );
        assert_eq!(body_text(apk).await, "PK-APK");

        let version = get_resp(pwa.path(), admin.path(), "/android/version.json").await;
        assert_eq!(version.status(), StatusCode::OK);
        assert!(body_text(version).await.contains("0.1.0"));

        // 許可リスト外のファイルは存在しても配信しない。
        let other = get_resp(pwa.path(), admin.path(), "/android/secret.txt").await;
        assert_eq!(other.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn android_apk_missing_is_404() {
        let pwa = pwa_dist();
        let admin = admin_dist();
        for uri in ["/android/agent-desk.apk", "/android/version.json"] {
            let resp = get_resp(pwa.path(), admin.path(), uri).await;
            assert_eq!(resp.status(), StatusCode::NOT_FOUND, "uri={uri}");
        }
    }

    #[tokio::test]
    async fn missing_pwa_file_is_404() {
        let pwa = tempfile::tempdir().expect("tmp"); // 空dist（未ビルド想定）。
        let admin = admin_dist();
        let resp = get_resp(pwa.path(), admin.path(), "/manifest.webmanifest").await;
        assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    }
}

#[cfg(test)]
mod site_verification_tests {
    //! #124: google-site-verification meta の index.html 差し込み（旧 `src/server.ts` の index.html 分岐）。
    use super::{mount_pwa, mount_static, site_verification_meta};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::Router;
    use std::fs;
    use tower::ServiceExt;

    const ADMIN_INDEX: &str =
        "<html><head>\n<!-- GOOGLE_SITE_VERIFICATION -->\n<title>admin</title></head>ADMIN-SHELL</html>";
    const PWA_INDEX: &str =
        "<html><head>\n<!-- GOOGLE_SITE_VERIFICATION -->\n<title>pwa</title></head>PWA-SHELL</html>";
    const META: &str = r#"<meta name="google-site-verification" content="abc123-XYZ_" />"#;

    fn admin_dist() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tmp");
        fs::write(dir.path().join("index.html"), ADMIN_INDEX).expect("index");
        fs::write(dir.path().join("404.html"), "<html>NOT-FOUND</html>").expect("404");
        fs::write(dir.path().join("manifest.json"), "{}").expect("manifest");
        dir
    }

    fn pwa_dist() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tmp");
        fs::write(dir.path().join("index.html"), PWA_INDEX).expect("index");
        dir
    }

    /// 実運用と同じ PWA → admin static の組み合わせ。
    fn app(pwa: &std::path::Path, admin: &std::path::Path, value: Option<&str>) -> Router {
        mount_static(mount_pwa(Router::new(), pwa, value), admin, value)
    }

    async fn get_with(
        router: Router,
        uri: &str,
        accept_encoding: Option<&str>,
    ) -> axum::response::Response {
        let mut req = Request::builder().uri(uri);
        if let Some(ae) = accept_encoding {
            req = req.header("accept-encoding", ae);
        }
        router
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    fn header(resp: &axum::response::Response, name: &str) -> Option<String> {
        resp.headers()
            .get(name)
            .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
    }

    async fn body_text(resp: axum::response::Response) -> String {
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// 管理画面の index.html（直接・`/manage`・SPA フォールバック）と PWA シェル（`/` 他）の全経路。
    const INDEX_URIS: [&str; 6] = [
        "/",
        "/chat",
        "/manage",
        "/manage/",
        "/manage/index.html",
        "/manage/dashboard/tasks",
    ];

    #[tokio::test]
    async fn configured_value_is_injected_into_every_index_html_with_no_cache() {
        let (pwa, admin) = (pwa_dist(), admin_dist());
        for uri in INDEX_URIS {
            let resp = get_with(
                app(pwa.path(), admin.path(), Some("abc123-XYZ_")),
                uri,
                None,
            )
            .await;
            assert_eq!(resp.status(), StatusCode::OK, "uri={uri}");
            assert_eq!(
                header(&resp, "cache-control").as_deref(),
                Some("no-cache, no-store, must-revalidate"),
                "uri={uri}"
            );
            assert_eq!(
                header(&resp, "content-type").as_deref(),
                Some("text/html; charset=utf-8"),
                "uri={uri}"
            );
            let text = body_text(resp).await;
            assert!(text.contains(META), "uri={uri} body={text}");
            assert!(
                !text.contains("<!-- GOOGLE_SITE_VERIFICATION -->"),
                "uri={uri} body={text}"
            );
            let shell = if uri.starts_with("/manage") {
                "ADMIN-SHELL"
            } else {
                "PWA-SHELL"
            };
            assert!(text.contains(shell), "uri={uri} body={text}");
        }
    }

    #[tokio::test]
    async fn unset_value_leaves_index_html_byte_for_byte() {
        let (pwa, admin) = (pwa_dist(), admin_dist());
        for value in [None, Some(""), Some("   ")] {
            for uri in INDEX_URIS {
                let resp = get_with(app(pwa.path(), admin.path(), value), uri, None).await;
                assert_eq!(resp.status(), StatusCode::OK, "uri={uri}");
                let expected = if uri.starts_with("/manage") {
                    ADMIN_INDEX
                } else {
                    PWA_INDEX
                };
                assert_eq!(body_text(resp).await, expected, "uri={uri} value={value:?}");
            }
        }
    }

    #[tokio::test]
    async fn value_is_escaped_as_html_attribute() {
        let (pwa, admin) = (pwa_dist(), admin_dist());
        let value = r#"x"><script>alert('1')</script>&"#;
        for uri in ["/", "/manage/"] {
            let resp = get_with(app(pwa.path(), admin.path(), Some(value)), uri, None).await;
            let text = body_text(resp).await;
            assert!(
                text.contains(
                    r#"<meta name="google-site-verification" content="x&quot;&gt;&lt;script&gt;alert(&#39;1&#39;)&lt;/script&gt;&amp;" />"#
                ),
                "uri={uri} body={text}"
            );
            assert!(!text.contains("<script>"), "uri={uri} body={text}");
        }
    }

    #[tokio::test]
    async fn stale_precompressed_index_html_is_not_served() {
        // ServeDir の precompressed（`.br`/`.gz`）を index.html に使うと置換前の古い内容が返るため、
        // index.html は常に素のファイルを読んで置換する（他の資産の配信経路は変えない）。
        let (pwa, admin) = (pwa_dist(), admin_dist());
        fs::write(admin.path().join("index.html.br"), "STALE-BR").expect("br");
        fs::write(admin.path().join("index.html.gz"), "STALE-GZ").expect("gz");
        for uri in [
            "/manage",
            "/manage/",
            "/manage/index.html",
            "/manage/dashboard/tasks",
        ] {
            let resp = get_with(
                app(pwa.path(), admin.path(), Some("abc123-XYZ_")),
                uri,
                Some("br, gzip"),
            )
            .await;
            assert_eq!(resp.status(), StatusCode::OK, "uri={uri}");
            assert_eq!(header(&resp, "content-encoding"), None, "uri={uri}");
            let text = body_text(resp).await;
            assert!(text.contains(META), "uri={uri} body={text}");
            assert!(!text.contains("STALE"), "uri={uri} body={text}");
        }

        // index.html 以外は従来どおり ServeDir（precompressed 含む）で配信される。
        fs::write(admin.path().join("manifest.json.gz"), "GZ-MANIFEST").expect("gz");
        let resp = get_with(
            app(pwa.path(), admin.path(), Some("abc123-XYZ_")),
            "/manage/manifest.json",
            Some("gzip"),
        )
        .await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(header(&resp, "content-encoding").as_deref(), Some("gzip"));
        assert_eq!(body_text(resp).await, "GZ-MANIFEST");
    }

    #[test]
    fn meta_tag_is_none_for_blank_and_trims_value() {
        assert_eq!(site_verification_meta(None), None);
        assert_eq!(site_verification_meta(Some("  ")), None);
        assert_eq!(
            site_verification_meta(Some(" abc123-XYZ_ ")).as_deref(),
            Some(META)
        );
    }
}
