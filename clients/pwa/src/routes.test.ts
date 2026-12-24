import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { it } from "node:test";
import { createMemoryHistory, createRouter } from "vue-router";
import { routes } from "./routes";

const STATIC_FILES = new URL(
	"../../../crates/yuuka-web/src/static_files.rs",
	import.meta.url,
);

/** サーバーが PWA の画面を返すパス（Rust の `PWA_SHELL_ROUTES`）。 */
function servedPaths(): string[] {
	const source = readFileSync(STATIC_FILES, "utf8");
	const list = /const PWA_SHELL_ROUTES: [^=]+= \[([^\]]*)\]/.exec(source)?.[1];
	assert.ok(list, "static_files.rs に PWA_SHELL_ROUTES が見つからない");
	return [...list.matchAll(/"([^"]+)"/g)].map(([, path]) => path);
}

it("matches the server's shell routes, including redirects", () => {
	// 入れ子や別名も展開した、実際に開けるパスで比べる。
	const router = createRouter({ history: createMemoryHistory(), routes });
	const pages = router.getRoutes().map((route) => route.path);
	assert.deepEqual(servedPaths().sort(), pages.sort());
});
