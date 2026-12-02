// ─────────────────────────────────────────────────────────────────────────────
// router.ts の純粋関数の単体テスト（#34）。
//
// cleanPath/isPublicPath/isAllowedReturnPath は BASE_PATH（import.meta.env.BASE_URL）に
// 依存しないため、通常の静的 import で検証する。
//
// withBasePath/resolveRoute/resolveReturnTarget は BASE_PATH（"/manage"）に依存するが、Vitest は（vite build/dev と
// 異なり）frontend/vite.config.ts の `base` を `import.meta.env.BASE_URL` へ自動反映しない
// （実測: 素の import では常に "/" になる）。そのため該当 describe だけ `vi.stubEnv` で
// `BASE_URL` を本番と同じ "/manage/" に固定し、`vi.resetModules()` でモジュールキャッシュを
// 破棄してから router.ts を再度 import して BASE_PATH を再評価させる。
// ─────────────────────────────────────────────────────────────────────────────

import { beforeAll, describe, expect, it, vi } from "vitest";
import { ADMIN_SECTIONS } from "./managementSections";
import { cleanPath, isAllowedReturnPath, isPublicPath } from "./router";

describe("cleanPath", () => {
	it("strips query and hash", () => {
		expect(cleanPath("/bot/dashboard?foo=1#frag")).toBe("/bot/dashboard");
	});

	it("strips trailing slash", () => {
		expect(cleanPath("/bot/dashboard/")).toBe("/bot/dashboard");
	});

	it("collapses empty path to /", () => {
		expect(cleanPath("")).toBe("/");
		expect(cleanPath("/")).toBe("/");
	});

	it("never strips BASE_PATH (pure function, no /admin awareness)", () => {
		// cleanPath はアプリ相対パスの正規化のみを行う。物理 URL（/admin プレフィックス付き）を
		// 渡した場合でも BASE_PATH を剥がさない（それは stripBasePath/resolveRoute の責務）。
		expect(cleanPath("/admin")).toBe("/admin");
		expect(cleanPath("/admin/bot/dashboard")).toBe("/admin/bot/dashboard");
	});
});

describe("isPublicPath", () => {
	it("matches §8 PUBLIC_PATHS", () => {
		expect(isPublicPath("/usage")).toBe(true);
		expect(isPublicPath("/terms")).toBe(true);
		expect(isPublicPath("/privacy")).toBe(true);
		expect(isPublicPath("/tasks/guide")).toBe(true);
	});

	it("rejects everything else", () => {
		expect(isPublicPath("/")).toBe(false);
		expect(isPublicPath("/bot/dashboard")).toBe(false);
		expect(isPublicPath("/login")).toBe(false);
		expect(isPublicPath("/admin")).toBe(false);
	});
});

describe("isAllowedReturnPath (open-redirect 対策・#34 症状4)", () => {
	it("allows same-origin absolute app paths", () => {
		expect(isAllowedReturnPath("/bot/dashboard")).toBe(true);
		expect(isAllowedReturnPath("/")).toBe(true);
		expect(isAllowedReturnPath("/admin")).toBe(true);
		expect(isAllowedReturnPath("/bot/dashboard?tab=x&y=1")).toBe(true);
		expect(isAllowedReturnPath("/device?code=WDJB-MJHT")).toBe(true);
	});

	it("allows same-origin PWA paths (PWA からの共有ログイン往復)", () => {
		// PWA（clients/pwa）は `/admin/login?returnTo=<現在位置>` へ送り出す。戻り先はこれらの
		// 同一オリジン絶対パス（管理画面 `/admin` 配下に限らない）。
		for (const p of [
			"/",
			"/chat",
			"/todo",
			"/calendar",
			"/finance",
			"/notes",
			"/settings",
			"/chat?from=chat",
			"/calendar?month=2026-08#d15",
		]) {
			expect(isAllowedReturnPath(p), p).toBe(true);
		}
	});

	it("rejects empty/missing input", () => {
		expect(isAllowedReturnPath(null)).toBe(false);
		expect(isAllowedReturnPath(undefined)).toBe(false);
		expect(isAllowedReturnPath("")).toBe(false);
	});

	it("rejects paths that don't start with a single /", () => {
		expect(isAllowedReturnPath("bot/dashboard")).toBe(false);
		expect(isAllowedReturnPath("relative/path")).toBe(false);
	});

	it("rejects scheme-relative URLs (host swap)", () => {
		expect(isAllowedReturnPath("//evil.example")).toBe(false);
		expect(isAllowedReturnPath("///evil.example")).toBe(false);
		expect(isAllowedReturnPath("//evil.example/x")).toBe(false);
	});

	it("rejects absolute URLs with a scheme", () => {
		expect(isAllowedReturnPath("http://evil.example")).toBe(false);
		expect(isAllowedReturnPath("https://evil.example/admin")).toBe(false);
		expect(isAllowedReturnPath("javascript:alert(1)")).toBe(false);
	});

	it("rejects backslash tricks that browsers may treat as scheme-relative", () => {
		expect(isAllowedReturnPath("/\\evil.example")).toBe(false);
		expect(isAllowedReturnPath("\\\\evil.example")).toBe(false);
	});

	it("rejects control-character smuggling that URL parsing would turn scheme-relative", () => {
		// WHATWG URL はタブ/改行を除去してから解析するため、"/\t/evil.example" は
		// 一見 "//" で始まっていなくても実質 "//evil.example" に化ける。
		expect(isAllowedReturnPath("/\t/evil.example")).toBe(false);
		expect(isAllowedReturnPath("/\n/evil.example")).toBe(false);
	});

	it("allows percent-encoded slashes in the path segment (still same-origin)", () => {
		// %2F はブラウザ側でパスセパレータとして展開されないため、オープンリダイレクトにならない。
		expect(isAllowedReturnPath("/%2F%2Fevil.example")).toBe(true);
	});
});

// ── BASE_PATH（"/manage"）依存の関数 ─────────────────────────────────────────
describe("with BASE_PATH=/manage (frontend/vite.config.ts の base と一致)", () => {
	let withBasePath: (path: string) => string;
	let resolveRoute: (input: URL | string) => {
		view: string;
		tab?: string;
		params?: Record<string, string>;
	};
	let resolveReturnTarget: (
		returnTo: string | null | undefined,
	) => { kind: "app"; path: string } | { kind: "external"; href: string };

	beforeAll(async () => {
		vi.resetModules();
		vi.stubEnv("BASE_URL", "/manage/");
		// 上の describe 群が既に読み込んだ（BASE_URL="/" 時点の）router.ts とは別インスタンスとして
		// 再評価させる（resetModules によりキャッシュが破棄され、この import で BASE_PATH が
		// "/manage" として再計算される）。
		const mod = await import("./router");
		withBasePath = mod.withBasePath;
		resolveRoute = mod.resolveRoute;
		resolveReturnTarget = mod.resolveReturnTarget;
	});

	describe("withBasePath", () => {
		it("prefixes app-relative paths with BASE_PATH", () => {
			expect(withBasePath("/bot/dashboard")).toBe("/manage/bot/dashboard");
			expect(withBasePath("/login")).toBe("/manage/login");
		});

		it("maps the app root to BASE_PATH + trailing slash", () => {
			expect(withBasePath("/")).toBe("/manage/");
		});

		it("maps the in-app admin route to /manage/admin", () => {
			// アプリ相対パス "/admin"（AdminOverlay・管理者設定）は配信プレフィックス "/manage" の下に載る。
			// 物理 URL は "/manage/admin"（以前は "/admin/admin" だった）。
			expect(withBasePath("/admin")).toBe("/manage/admin");
		});

		it("prefixes admin section paths, including queries and fragments", () => {
			expect(withBasePath("/admin/users?sort=name#list")).toBe(
				"/manage/admin/users?sort=name#list",
			);
			expect(withBasePath("/admin/")).toBe("/manage/admin/");
		});
	});

	describe("resolveRoute (物理 URL 入力を前提とする)", () => {
		const toUrl = (path: string) => new URL(path, "http://localhost");

		it("resolves the physical SPA root to the bots view", () => {
			expect(resolveRoute(toUrl("/manage")).view).toBe("bots");
			expect(resolveRoute(toUrl("/manage/")).view).toBe("bots");
		});

		it.each(
			ADMIN_SECTIONS,
		)("keeps the admin view when navigating to $key and after reloading", ({
			key,
		}) => {
			const path = withBasePath(`/admin/${key}`);
			expect(path).toBe(`/manage/admin/${key}`);
			expect(resolveRoute(toUrl(path))).toEqual({
				view: "admin",
				params: { section: key },
			});
			const target = resolveReturnTarget(path);
			expect(target).toEqual({ kind: "app", path: `/admin/${key}` });
			if (target.kind === "app") {
				expect(withBasePath(target.path)).toBe(path);
			}
		});

		it("resolves the physical /manage/admin path to the admin view", () => {
			expect(resolveRoute(toUrl("/manage/admin")).view).toBe("admin");
		});

		it("resolves public pages under the admin prefix", () => {
			expect(resolveRoute(toUrl("/manage/usage")).view).toBe("usage");
			expect(resolveRoute(toUrl("/manage/terms")).view).toBe("terms");
			expect(resolveRoute(toUrl("/manage/privacy")).view).toBe("privacy");
			expect(resolveRoute(toUrl("/manage/tasks/guide")).view).toBe(
				"tasks-guide",
			);
		});

		it("resolves /device and keeps the ?code= param", () => {
			const resolved = resolveRoute(toUrl("/manage/device?code=WDJB-MJHT"));
			expect(resolved.view).toBe("device");
			expect(resolved.params).toEqual({ code: "WDJB-MJHT" });
		});

		it("resolves bot tabs and falls back to the default tab for unknown ones", () => {
			expect(resolveRoute(toUrl("/manage/bot/reminders")).tab).toBe(
				"reminders",
			);
			// 削除したタブ（タスク・予定・家計）は既定タブへ。
			expect(resolveRoute(toUrl("/manage/bot/tasks")).tab).toBe("dashboard");
			expect(resolveRoute(toUrl("/manage/bot/features")).tab).toBe("features");
			expect(resolveRoute(toUrl("/manage/bot/does-not-exist")).tab).toBe(
				"dashboard",
			);
			expect(resolveRoute(toUrl("/manage/bot")).tab).toBe("dashboard");
		});

		it("does not redirect tabs removed by the settings restructure", () => {
			// 旧 URL は転送せず、未知タブとして既定タブを開く。
			for (const old of ["config", "devices", "mcp"]) {
				expect(resolveRoute(toUrl(`/manage/bot/${old}`)).tab, old).toBe(
					"dashboard",
				);
			}
		});

		it("falls back to notfound for unknown paths under the admin prefix", () => {
			expect(resolveRoute(toUrl("/manage/nope")).view).toBe("notfound");
		});
	});
	describe("resolveReturnTarget (returnTo は常に物理パス)", () => {
		it("sends PWA paths to a full-page navigation, not into the admin SPA", () => {
			// これまで `/todo` は navigateTo で `/manage/todo` 相当（管理画面の未知ルート→Bot 選択）に化けていた。
			expect(resolveReturnTarget("/")).toEqual({
				kind: "external",
				href: "/",
			});
			expect(resolveReturnTarget("/todo")).toEqual({
				kind: "external",
				href: "/todo",
			});
			expect(resolveReturnTarget("/chat?from=chat#latest")).toEqual({
				kind: "external",
				href: "/chat?from=chat#latest",
			});
			expect(resolveReturnTarget("/settings")).toEqual({
				kind: "external",
				href: "/settings",
			});
		});

		it("keeps admin-prefixed physical paths inside the SPA (app-relative)", () => {
			expect(resolveReturnTarget("/manage/bot/dashboard")).toEqual({
				kind: "app",
				path: "/bot/dashboard",
			});
			expect(resolveReturnTarget("/manage")).toEqual({
				kind: "app",
				path: "/",
			});
			expect(resolveReturnTarget("/manage/")).toEqual({
				kind: "app",
				path: "/",
			});
			// 物理 `/manage/admin` は AdminOverlay（アプリ相対 `/admin`）。
			expect(resolveReturnTarget("/manage/admin")).toEqual({
				kind: "app",
				path: "/admin",
			});
			expect(resolveReturnTarget("/manage/device?code=WDJB-MJHT#x")).toEqual({
				kind: "app",
				path: "/device?code=WDJB-MJHT#x",
			});
		});

		it("does not treat look-alike prefixes as the admin SPA", () => {
			expect(resolveReturnTarget("/manager")).toEqual({
				kind: "external",
				href: "/manager",
			});
			expect(resolveReturnTarget("/manage-tools/x")).toEqual({
				kind: "external",
				href: "/manage-tools/x",
			});
		});

		it("sends old /admin/... paths to a full-page navigation (the server redirects them to /manage/...)", () => {
			expect(resolveReturnTarget("/admin/bot/tasks")).toEqual({
				kind: "external",
				href: "/admin/bot/tasks",
			});
		});

		it("normalises dot segments so the check and the real destination agree", () => {
			expect(resolveReturnTarget("/manage/../todo")).toEqual({
				kind: "external",
				href: "/todo",
			});
			expect(resolveReturnTarget("/todo/../manage/bot/tasks")).toEqual({
				kind: "app",
				path: "/bot/tasks",
			});
		});

		it("falls back to the app home for missing or unsafe returnTo (no open redirect)", () => {
			const home = { kind: "app", path: "/" };
			for (const bad of [
				null,
				undefined,
				"",
				"todo",
				"//evil.example",
				"//evil.example/todo",
				"///evil.example",
				"/\\evil.example",
				"\\\\evil.example",
				"/\t/evil.example",
				"https://evil.example/todo",
				"javascript:alert(1)",
			]) {
				expect(resolveReturnTarget(bad), String(bad)).toEqual(home);
			}
		});
	});
});
