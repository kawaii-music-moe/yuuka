// キャッシュ名はビルドごとに変わる。`BUILD_ID` の値は本番ビルド時に Vite プラグイン
// （vite.config.ts の `serviceWorkerBuildIdPlugin`）がバンドルの出力ファイル名から求めた ID に
// 置き換える。activate で今のビルド以外のキャッシュを消すので、デプロイのたびに古いハッシュ名の
// JS/CSS が溜まり続けることはない（#40: 固定キャッシュ名のままだと古いキャッシュが永久に残り、
// 白画面の原因になっていた。#331）。dev サーバーでは置き換えないので固定名のまま動く。
const BUILD_ID = "__YUUKA_BUILD_ID__";
const CACHE = `agent-desk-${BUILD_ID}`;
// ナビゲーション（SPA のシェル index.html）を保存するキー。どの画面の URL でも同じ index.html が
// 返るので 1 件にまとめ、URL（パス＋クエリ）ごとにエントリが増え続けないようにする。オフラインで
// 開くと、このシェルが要求された URL のまま描画されるので、最後に開いた画面がそのまま出る。
const SHELL_KEY = "/";
// '/' はここに含めない。ナビゲーションは常にネットワーク優先（下の fetch ハンドラ）
// なので、事前キャッシュすると逆に古い index.html を掴む危険がある。
const ASSETS = ["/manifest.webmanifest", "/icons/app-icon.svg"];

self.addEventListener("install", (event) => {
	event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(ASSETS)));
	self.skipWaiting();
});

self.addEventListener("activate", (event) => {
	event.waitUntil(
		caches
			.keys()
			.then((keys) =>
				Promise.all(
					staleCacheNames(keys, CACHE).map((key) => caches.delete(key)),
				),
			)
			.then(() => self.clients.claim()),
	);
});

/** 今のキャッシュ（`current`）以外を削除対象として返す。 */
function staleCacheNames(keys, current) {
	return keys.filter((key) => key !== current);
}

// 管理画面（共有ログイン含む）はこの PWA とは別アプリ。同一オリジン・同一スコープ('/')
// に間借りしているため SW 自体は避けられないが、fetch を横取りしないことで実質的に
// このキャッシュ戦略の影響範囲から外す（#40 付随課題: 管理画面を開いても PWA の SW が
// キャッシュを差し込んでしまう問題への対処）。
function isAdminPath(pathname) {
	return (
		pathname === "/login" ||
		pathname.startsWith("/login/") ||
		pathname === "/manage" ||
		pathname.startsWith("/manage/") ||
		// 旧配信先（サーバーが /manage へ転送する）
		pathname === "/admin" ||
		pathname.startsWith("/admin/")
	);
}

/** Vite が発行するハッシュ付き資産（`/assets/<名前>-<8文字以上のハッシュ>.<拡張子>`）か。 */
function isHashedAsset(pathname) {
	return /^\/assets\/(?:.*\/)?[^/]+-[A-Za-z0-9_-]{8,}\.[A-Za-z0-9]+$/.test(
		pathname,
	);
}

/**
 * リクエストの扱いを決める。
 * - "bypass": SW は横取りせずブラウザに任せる
 * - "navigate": ネットワーク優先。成功したらシェルを 1 件だけ保存し、オフライン時はそれを返す
 * - "cache-first": キャッシュに当たれば取り直さない（中身の変わらないハッシュ付き資産）
 * - "stale-while-revalidate": キャッシュを返しつつ裏で取り直す（manifest・アイコン等のハッシュなし資産）
 */
function strategyFor(url, method, mode, origin) {
	if (method !== "GET") return "bypass";
	// Let the browser handle cross-origin resources directly. Fetches initiated
	// by this worker are governed by the worker script's connect-src CSP, which
	// may be stricter than the page's img-src/font-src/style-src policies.
	if (url.origin !== origin) return "bypass";
	const { pathname } = url;
	// 音声モデル（/tts-models/・1 ファイル数百 MB）は Cache Storage に入れない。ページ側が OPFS に保存する。
	// Android アプリ（/android/・APK と version.json）も大きく、デプロイで中身が変わるため常にネットワークから取る。
	if (
		pathname.startsWith("/api/") ||
		pathname.startsWith("/tts-models/") ||
		pathname.startsWith("/android/") ||
		isAdminPath(pathname)
	)
		return "bypass";
	if (mode === "navigate") return "navigate";
	// 音声合成の WASM（onnxruntime・約 25 MB）は Cache Storage に入れず、ブラウザの HTTP キャッシュに
	// 任せる。名前にハッシュが付くので、サーバーが immutable を付けて返す（static_files.rs の
	// is_hashed_asset）。Cache Storage に入れるとデプロイのたびに丸ごと複製され、容量を圧迫する。
	if (pathname.endsWith(".wasm")) return "bypass";
	if (isHashedAsset(pathname)) return "cache-first";
	return "stale-while-revalidate";
}

/** シェルとして保存してよいナビゲーション応答か（エラーやリダイレクト後のページは保存しない）。 */
function isCacheableShell(response) {
	return (
		response.ok &&
		response.type === "basic" &&
		!response.redirected &&
		(response.headers.get("content-type") ?? "").includes("text/html")
	);
}

/**
 * 成功した応答を保存する。`clone()` はページに返す前（本文が読まれる前）に同期的に取る。
 * 呼び出し側は `fetch` の直後（`respondWith` に渡す前）にこの関数を呼ぶ反応を登録するので、
 * ページ側が先に本文を読み切って clone に失敗することはない。
 */
function putInCache(key, response) {
	const copy = response.clone();
	return caches.open(CACHE).then((cache) => cache.put(key, copy));
}

/** ネットワークの応答を（条件を満たせば）保存する処理を、SW の寿命に紐づけて登録する。 */
function storeWhenDone(event, network, key, shouldStore) {
	event.waitUntil(
		network
			.then((response) =>
				shouldStore(response) ? putInCache(key, response) : undefined,
			)
			.catch(() => {}),
	);
}

function isOk(response) {
	return response.ok;
}

// ── プッシュ通知（Web Push・docs/design/web_push.md） ──

/** サーバーが送る JSON（`crates/yuuka-device/src/web_push`）を、通知の題名と中身にする。 */
function notificationFrom(text) {
	let data;
	try {
		data = JSON.parse(text);
	} catch {
		// 読めなくても通知は必ず出す（出さないとブラウザが購読を取り消すことがある）。
	}
	const textOf = (value) =>
		typeof value === "string" && value ? value : undefined;
	const agent = textOf(data?.agent);
	return {
		title: textOf(data?.title) ?? "Yuuka",
		options: {
			body: textOf(data?.body) ?? "新しいお知らせがあります。",
			tag: textOf(data?.tag),
			data: {
				url: agent ? `/chat?agent=${encodeURIComponent(agent)}` : "/chat",
			},
		},
	};
}

/** 開いている PWA があればその画面で、無ければ新しい画面で開く。 */
async function openFromNotification(url) {
	const windows = await self.clients.matchAll({
		type: "window",
		includeUncontrolled: true,
	});
	const client = windows.find(
		(window) => !isAdminPath(new URL(window.url).pathname),
	);
	if (!client) return self.clients.openWindow(url);
	// 書きかけの入力を消さないよう、読み込み直さずに画面の移動だけを頼む（src/main.ts が受け取る）。
	client.postMessage({ type: "open-notification", url });
	return client.focus();
}

function sendSubscription(method, body) {
	return fetch("/api/me/push-subscriptions", {
		method,
		credentials: "include",
		headers: { "content-type": "application/json" },
		body: JSON.stringify(body),
	});
}

/** ブラウザが購読を取り替えたら、新しい宛先をサーバーに登録し直す。 */
async function renewSubscription(previous, renewed) {
	const applicationServerKey = previous?.options?.applicationServerKey;
	const next =
		renewed ??
		(applicationServerKey
			? await self.registration.pushManager.subscribe({
					userVisibleOnly: true,
					applicationServerKey,
				})
			: undefined);
	if (next) await sendSubscription("POST", next);
	if (previous)
		await sendSubscription("DELETE", { endpoint: previous.endpoint });
}

self.addEventListener("push", (event) => {
	const { title, options } = notificationFrom(event.data?.text() ?? "");
	event.waitUntil(self.registration.showNotification(title, options));
});

self.addEventListener("notificationclick", (event) => {
	event.notification.close();
	event.waitUntil(
		openFromNotification(event.notification.data?.url ?? "/chat"),
	);
});

self.addEventListener("pushsubscriptionchange", (event) => {
	event.waitUntil(
		renewSubscription(event.oldSubscription, event.newSubscription),
	);
});

self.addEventListener("fetch", (event) => {
	const { request } = event;
	const url = new URL(request.url);
	const strategy = strategyFor(
		url,
		request.method,
		request.mode,
		self.location.origin,
	);
	if (strategy === "bypass") return;

	if (strategy === "navigate") {
		// ナビゲーションはネットワーク優先。デプロイで資産のハッシュ名が変わっても、
		// 古い HTML が削除済みの JS/CSS を参照して白画面になることを防ぐ。オフライン時
		// のみキャッシュへフォールバックする。
		const network = fetch(request);
		storeWhenDone(event, network, SHELL_KEY, isCacheableShell);
		event.respondWith(
			// オフライン等でネットワークが失敗した場合のみキャッシュへフォールバックする。
			// 何もキャッシュされていない初回オフライン訪問でも respondWith に undefined を
			// 渡さないよう、最後は Response.error() で必ず Response を返す。
			network.catch(
				async () =>
					(await caches.match(SHELL_KEY, { cacheName: CACHE })) ??
					Response.error(),
			),
		);
		return;
	}

	if (strategy === "cache-first") {
		// ハッシュ付き資産は中身が変わらないので、キャッシュに当たればネットワークへは行かない。
		event.respondWith(
			caches.match(request, { cacheName: CACHE }).then((cached) => {
				if (cached) return cached;
				const network = fetch(request);
				storeWhenDone(event, network, request, isOk);
				return network;
			}),
		);
		return;
	}

	// manifest/icons 等ハッシュなし資産は stale-while-revalidate で追従させる。
	const network = fetch(request);
	storeWhenDone(event, network, request, isOk);
	event.respondWith(
		caches
			.match(request, { cacheName: CACHE })
			.then((cached) => cached ?? network.catch(() => Response.error())),
	);
});
