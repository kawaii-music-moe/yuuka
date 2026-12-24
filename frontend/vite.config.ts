import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig, type HtmlTagDescriptor, type Plugin } from "vite";
import { VitePWA } from "vite-plugin-pwa";

// API の proxy 先。既定は systemd の dev API（yuuka-dev.service・3403）。VITE_API_TARGET で切り替える
const API = process.env.VITE_API_TARGET ?? "http://127.0.0.1:3403";

// P1a: vite-plugin-pwa の virtual:pwa-register は `workbox-window` を import するが、
// pnpm の厳格 hoist 配置では bare specifier が top-level から解決できず rolldown が
// "failed to resolve import workbox-window" で落ちる。plugin のネストした dep を絶対パスで
// 解決して alias する（fresh install / .pnpm symlink いずれのレイアウトでも動く版）。
const require = createRequire(import.meta.url);
function resolveWorkboxWindow(): string | undefined {
	// 1) 通常解決（hoist されていれば効く）
	try {
		return require.resolve("workbox-window");
	} catch {
		/* fall through */
	}
	// 2) .pnpm ストア内をバージョン非依存でグロブ
	try {
		const pnpmDir = path.resolve(__dirname, "../node_modules/.pnpm");
		const dir = fs.readdirSync(pnpmDir).find((d) => /^workbox-window@/.test(d));
		if (dir) {
			const pkgJson = path.join(
				pnpmDir,
				dir,
				"node_modules/workbox-window/package.json",
			);
			return createRequire(pkgJson).resolve("workbox-window");
		}
	} catch {
		/* fall through */
	}
	return undefined;
}
const workboxWindowPath = resolveWorkboxWindow();

// dev 専用・opt-in: PWA（clients/pwa の dev server）と管理画面（この dev server）を別ポートで
// 動かす構成（`pnpm dev:client:mock`・scripts/dev-client-mock.mjs）では、共有ログイン
// （/manage/login）後の returnTo が PWA のパス（/todo 等）になる。管理画面は base "/manage/" 配下
// でしか配信されないため、そのままフルページ遷移すると dev server の base 外＝404 になる。
// `VITE_PWA_DEV_SERVER` が指定されたときだけ、/manage・/api・/ws 以外の GET/HEAD をそちらへ
// リダイレクトして本番（同一オリジンで PWA が / を配信）と同じ往復を再現する。
// 未指定（`pnpm dev` 単体）では何もしない。
function pwaDevelopmentRedirectPlugin(): Plugin | null {
	const pwaDevServer = process.env.VITE_PWA_DEV_SERVER;
	if (!pwaDevServer) return null;
	return {
		name: "yuuka-pwa-development-redirect",
		configureServer(server) {
			server.middlewares.use((request, response, next) => {
				if (request.method !== "GET" && request.method !== "HEAD")
					return next();
				const pathname = new URL(request.url ?? "/", "http://localhost")
					.pathname;
				const ours = /^\/(manage|api|ws)(\/|$)/.test(pathname);
				if (ours) return next();
				response.statusCode = 302;
				response.setHeader("Location", `${pwaDevServer}${request.url}`);
				response.end();
			});
		},
	};
}

// dev 専用: 本番の Rust は `/manage` も `/manage/` と同じく管理画面を返すが、Vite の dev server は
// base "/manage/" と完全一致しない `/manage` を 404（"did you mean to visit /manage/"）にするため、
// `/manage/` へリダイレクトして揃える。クエリは保持する。
function adminTrailingSlashPlugin(): Plugin {
	return {
		name: "yuuka-admin-trailing-slash",
		configureServer(server) {
			server.middlewares.use((request, response, next) => {
				const url = new URL(request.url ?? "/", "http://localhost");
				if (url.pathname !== "/manage") return next();
				response.statusCode = 302;
				response.setHeader("Location", `/manage/${url.search}`);
				response.end();
			});
		},
	};
}

// アイコン。太さ（300）と大きさ（24）は 1 通りに固定し、塗りつぶし（FILL）だけを変えられるようにする。
// 可変の範囲を広げると、フォントが約 0.5MB から約 4MB になる。
const ICON_FONT_CSS =
	"https://fonts.googleapis.com/css2?family=Material+Symbols+Outlined:opsz,wght,FILL,GRAD@24,300,0..1,0";
// 文字。日本語の書体は太さを 1 つ足すごとに @font-face が 121 個増えるので、CSS で使う太さだけを挙げる。
const TEXT_FONT_CSS =
	"https://fonts.googleapis.com/css2?family=JetBrains+Mono:wght@400;500;600;700&family=Zen+Kaku+Gothic+New:wght@400;500;700;900&family=Roboto:wght@400;500;600;700;800&display=swap";

// index.html と mock.html に、同じフォントの指定を差し込む。
// - order: "pre" … Google のアイコンの CSS を、アプリの CSS より前に置く（後ろだと大きさの指定が負ける）。
// - アイコンの CSS は小さく、届く前に描くとアイコン名の文字が出てしまうので、そのまま待つ。
// - 文字の CSS は大きいので取り始めるだけにして描画を止めず、src/lib/textFonts.ts で後から付ける。
function googleFontsPlugin(): Plugin {
	const links: Record<string, string | boolean>[] = [
		{ rel: "preconnect", href: "https://fonts.googleapis.com" },
		{ rel: "preconnect", href: "https://fonts.gstatic.com", crossorigin: true },
		{ rel: "stylesheet", href: ICON_FONT_CSS },
		{ rel: "preload", as: "style", href: TEXT_FONT_CSS, id: "text-fonts" },
	];
	return {
		name: "yuuka-google-fonts",
		transformIndexHtml: {
			order: "pre",
			handler: () =>
				links.map(
					(attrs): HtmlTagDescriptor => ({
						tag: "link",
						attrs,
						injectTo: "head",
					}),
				),
		},
	};
}

export default defineConfig({
	root: __dirname,
	// #34: 管理画面 SPA は Rust 側で /manage 配下に nest される
	// （crates/yuuka-web/src/static_files.rs の ADMIN_PREFIX と一字一句一致させること）。
	// index.html 内の public/ 直下参照（manifest/icons/theme-init.js）は %BASE_URL% で
	// この base を反映させ、コンポーネント内の参照（materials/*）は import.meta.env.BASE_URL
	// を使う（どちらも public/ はビルド時に書き換えられないため）。
	base: "/manage/",
	publicDir: "public",
	build: {
		outDir: "../dist/public",
		// dist/public 配下をクリアする。PWA の出力先 dist/public/pwa（scripts/build-pwa.mjs）も
		// 消えるため、`pnpm build:pwa` は必ずこのビルドの後に実行すること（root の `pnpm build` はその順）。
		emptyOutDir: true,
		assetsDir: "assets", // ★固定: ハッシュ資産を assets/ 直下に集約（chunk 含む）
		assetsInlineLimit: 0, // CSP script-src 'self' 準拠: inline module/data-URI を出さない
	},
	plugins: [
		adminTrailingSlashPlugin(),
		pwaDevelopmentRedirectPlugin(),
		googleFontsPlugin(),
		svelte(),
		// Service Worker は **無効化**（selfDestroying）。
		// 経緯: autoUpdate + precache + StaleWhileRevalidate の構成では、アプリを開いたまま
		//   新ビルドがデプロイされるとブラウザ内の旧 SW が旧ハッシュ資産を掴んだまま
		//   cleanupOutdatedCaches で旧キャッシュを消し、新旧 CSS/JS が skew して画面が総崩れになる
		//   （遅延ビュー〔統合管理/管理者〕が先に、続いて他ページも表示不能＝進行性の白画面）。
		//   Svelte + Vite 移行後は資産ハッシュが頻繁に変わるため再デプロイ毎に再発していた。
		// 対処: selfDestroying:true で「自己解除 + 全キャッシュ削除」する sw.js を配信する。
		//   既存の壊れた SW を持つ全クライアントが次回ロードで自動回復し、以後は SW なしの
		//   プレーン SPA として動く（社内管理ポータルのためオフライン/インストール性の喪失は許容）。
		// 再有効化する場合は selfDestroying を外し、下記 workbox 設定へ戻す（ただし更新 skew の
		//   恒久対策〔資産の StaleWhileRevalidate 撤去・更新フロー是正〕を併せて行うこと）。
		VitePWA({
			selfDestroying: true,
			// 更新フローの単一責任者。skipWaiting/clientsClaim は明示しない
			//（autoUpdate + skipWaiting + clientsClaim の三点セットは新旧チャンク混在→白画面を再誘発するため禁止）。
			registerType: "autoUpdate",
			// 登録は main.ts の registerSW で明示（inline script を出さない = CSP準拠）
			injectRegister: null,
			// 既存の frontend/public/manifest.json を尊重（自前の webmanifest を生成・注入しない）
			manifest: false,
			workbox: {
				// Workbox ランタイムを sw.js にインライン化し
				// https://storage.googleapis.com/workbox-cdn の importScripts を消す（唯一の CSP 準拠要件）。
				inlineWorkboxRuntime: true,
				// precache manifest は Vite のハッシュ資産から自動生成（固定パス列挙を廃止）。
				// ★ html は precache しない（GSV 実行時置換をバイパスさせないため。注記(a)）。
				globPatterns: ["**/*.{js,css,woff2,png,svg,webp,json,ico}"],
				navigateFallback: "/index.html",
				// /api・/hook・/ws・/proxy を navigateFallback から除外
				navigateFallbackDenylist: [
					/^\/api\//,
					/^\/hook\//,
					/^\/ws\//,
					/^\/proxy\//,
				],
				runtimeCaching: [
					// index.html / "/" は precache せず NetworkFirst のみ（GSV 置換を必ず通す。注記(a)）
					{
						urlPattern: ({ url }) =>
							url.origin === self.location.origin &&
							!/^\/(api|hook|ws|proxy)\//.test(url.pathname) &&
							(url.pathname === "/" || url.pathname === "/index.html"),
						handler: "NetworkFirst",
						options: { cacheName: "app-shell" },
					},
					// その他 same-origin 静的資産（/api・/hook・/ws・/proxy は否定条件で除外）
					{
						urlPattern: ({ url }) =>
							url.origin === self.location.origin &&
							!/^\/(api|hook|ws|proxy)\//.test(url.pathname),
						handler: "StaleWhileRevalidate",
						options: { cacheName: "static" },
					},
				],
				// 旧キャッシュ掃除（旧 yuuka-v10 含む）
				cleanupOutdatedCaches: true,
			},
		}),
	],
	resolve: {
		alias: {
			// SvelteKit 風 import 記法（$lib/...）を frontend/src/lib へ解決
			$lib: path.resolve(__dirname, "src/lib"),
			// P1a: pnpm 厳格 hoist 環境で virtual:pwa-register の workbox-window import を解決
			...(workboxWindowPath ? { "workbox-window": workboxWindowPath } : {}),
		},
	},
	server: {
		port: 5173,
		// dev を Cloudflare Tunnel 経由の公開ホスト名（https）で開くため Host ヘッダ検証を外す。
		// ホスト名をハードコードしないよう true にしている（dev server 専用・本番ビルドには影響しない）。
		allowedHosts: true,
		// 真に必要なのは /api と /ws/chat のみ（§5.6 参照）
		proxy: {
			"/api": { target: API, changeOrigin: false },
			"/ws/chat": {
				target: API.replace("http", "ws"),
				ws: true,
				changeOrigin: false,
			},
		},
	},
});
