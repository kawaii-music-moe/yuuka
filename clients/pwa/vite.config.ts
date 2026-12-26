import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { fileURLToPath, URL } from "node:url";
import vue from "@vitejs/plugin-vue";
import { defineConfig, type Plugin } from "vite";
import { insertIconFontUrl } from "./src/icons";

// `public/sw.js` のキャッシュ名に埋め込むビルド ID の置き場所。
const SW_BUILD_ID_PLACEHOLDER = "__YUUKA_BUILD_ID__";

/**
 * 本番ビルドで `dist/sw.js` の `__YUUKA_BUILD_ID__` を、このビルドの ID に置き換える（#331）。
 *
 * ID は出力ファイル名（Vite のハッシュ付き名）の一覧から作るので、資産の中身が変わったビルドでだけ
 * 変わる。SW はこの ID をキャッシュ名に使い、activate で古いビルドのキャッシュを丸ごと消す。
 * public ディレクトリのコピーはバンドルの書き出し前に済んでいるので、`writeBundle` で書き換える。
 */
function serviceWorkerBuildIdPlugin(): Plugin {
	let outDir = "";
	let buildId = "";
	return {
		name: "yuuka-sw-build-id",
		apply: "build",
		configResolved(config) {
			outDir = resolve(config.root, config.build.outDir);
		},
		generateBundle(_options, bundle) {
			const names = Object.keys(bundle).sort().join("\n");
			buildId = createHash("sha256").update(names).digest("hex").slice(0, 12);
		},
		async writeBundle() {
			const path = resolve(outDir, "sw.js");
			const source = await readFile(path, "utf8");
			if (!source.includes(SW_BUILD_ID_PLACEHOLDER))
				throw new Error(
					`${path} に ${SW_BUILD_ID_PLACEHOLDER} が見つからない（キャッシュ名にビルド ID を埋め込めない）`,
				);
			await writeFile(
				path,
				source.replaceAll(SW_BUILD_ID_PLACEHOLDER, buildId),
			);
		},
	};
}

/** index.html に、使うアイコンだけを並べたフォントの URL を埋める（一覧は src/icons.ts）。 */
function iconFontPlugin(): Plugin {
	return {
		name: "yuuka-icon-font",
		transformIndexHtml: { order: "pre", handler: insertIconFontUrl },
	};
}

// 管理画面（共有ログイン）は `frontend`（Svelte + Vite）の dev server が配信する。
// 旧 `src/public` 直下の静的ファイルを読む方式は撤去済みの admin UI を参照しており
// ENOENT → 500 になっていた（#44）。frontend の dev server はこの Client と同じ既定
// ポート(5173)を使うため衝突を避けて別ポートで起動する
// （scripts/dev-client-mock.mjs 参照）。
const adminDevServer =
	process.env.VITE_ADMIN_DEV_SERVER ?? "http://localhost:5174";

function adminLoginRedirectPlugin(): Plugin {
	return {
		name: "yuuka-admin-login-redirect",
		configureServer(server) {
			server.middlewares.use((request, response, next) => {
				const url = new URL(request.url ?? "/", "http://localhost");
				const pathname = url.pathname;
				// オリジンを付けない相対リダイレクトにして、トンネル等の公開ホスト名で開いたときに
				// localhost へ飛ばされないようにする。クエリ（`returnTo` 等）は保持する。
				const redirect = (location: string) => {
					response.statusCode = 302;
					response.setHeader("Location", location);
					response.end();
				};
				if (pathname === "/manage") {
					// 本番の Rust は `/manage` も `/manage/` と同じく管理画面を返すが、frontend の dev server は
					// base `/manage/` と完全一致しない `/manage` を 404 にする（クエリ付きは下の proxy にも
					// 一致せず PWA 側に落ちる）ため、`/manage/` へ寄せる。
					redirect(`/manage/${url.search}`);
					return;
				}
				if (pathname === "/admin" || pathname.startsWith("/admin/")) {
					// 旧配信先 `/admin...` は本番の互換リダイレクトと同様に `/manage...` へ写す。
					const rest = pathname.slice("/admin".length) || "/";
					redirect(`/manage${rest}${url.search}`);
					return;
				}
				if (pathname !== "/login" && !pathname.startsWith("/login/"))
					return next();

				// 旧共有ログインのパス `/login` は本番の `GET /login` → `/manage/login` 互換
				// リダイレクトと同様に `/manage/login` へ写す（管理画面 SPA は `base: "/manage/"`
				// 配下でしか配信されない）。
				redirect(`/manage${request.url}`);
			});
		},
	};
}

export default defineConfig({
	base: "/",
	plugins: [
		adminLoginRedirectPlugin(),
		iconFontPlugin(),
		vue(),
		serviceWorkerBuildIdPlugin(),
	],
	resolve: {
		alias: {
			"@": fileURLToPath(new URL("./src", import.meta.url)),
			// onnxruntime-web の WASM 本体（package の exports に無いのでパスで参照する）。音声合成 Worker が ?url で読む。
			"onnxruntime-web-dist": fileURLToPath(
				new URL("./node_modules/onnxruntime-web/dist", import.meta.url),
			),
		},
	},
	// 音声合成 Worker（src/voice/tts/worker.ts）は ES module で出力する（onnxruntime-web が動的 import を使う）。
	worker: { format: "es" },
	// 事前バンドルすると onnxruntime-web が自分の WASM の場所を見失う。
	optimizeDeps: { exclude: ["onnxruntime-web"] },
	server: {
		// dev を Cloudflare Tunnel 経由の公開ホスト名（https）で開くため Host ヘッダ検証を外す。
		// ホスト名をハードコードしないよう true にしている（dev server 専用・本番ビルドには影響しない）。
		allowedHosts: true,
		proxy: {
			// `/manage` 配下は frontend の dev server へ透過プロキシして同一オリジンに見せる
			// （本番も同一オリジンで Rust が /manage を配信する）。別オリジンへ redirect すると
			// トンネル経由のアクセスでも localhost:5174 へ飛ばされてしまう。frontend は
			// `base: "/manage/"` なので `/@vite/client`・`/src/...`・HMR の WebSocket も
			// すべて `/manage/` 配下になり、この Client のモジュールグラフとは衝突しない。
			"^/manage(/|$)": { target: adminDevServer, changeOrigin: true, ws: true },
			"/api": {
				target: process.env.VITE_API_PROXY_TARGET ?? "http://localhost:3000",
				changeOrigin: true,
			},
			// 音声モデルは本番と同じく API サーバー（data/tts-models）から配信する。
			"/tts-models": {
				target: process.env.VITE_API_PROXY_TARGET ?? "http://localhost:3000",
				changeOrigin: true,
			},
		},
	},
});
