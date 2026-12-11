// public/sw.js（Service Worker・ビルドせずそのまま配信する素の JS）を vm で読み込み、キャッシュ判定と
// fetch ハンドラの振る舞いを確かめる。sw.js のトップレベルの関数宣言は vm のグローバルに載る。
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { describe, it } from "node:test";
import { fileURLToPath } from "node:url";
import { createContext, runInContext } from "node:vm";

const ORIGIN = "https://yuuka.test";
const source = readFileSync(
	fileURLToPath(new URL("../public/sw.js", import.meta.url)),
	"utf8",
);

type FakeRequest = { url: string; method: string; mode: string };
type FetchEvent = {
	request: FakeRequest;
	respondWith(response: Promise<Response>): void;
	waitUntil(promise: Promise<unknown>): void;
};

/** sw.js を新しい環境で読み込む。Cache Storage と fetch は記録付きの偽物にする。 */
function loadWorker(network: (url: string) => Promise<Response>) {
	const stores = new Map<string, Map<string, Response>>();
	const keyOf = (key: string | FakeRequest) =>
		new URL(typeof key === "string" ? key : key.url, ORIGIN).href;
	const listeners = new Map<string, (event: unknown) => void>();
	const fetched: string[] = [];
	const context = createContext({
		URL,
		Response,
		self: {
			location: { origin: ORIGIN },
			addEventListener: (type: string, listener: (event: unknown) => void) =>
				listeners.set(type, listener),
			skipWaiting: () => undefined,
			clients: { claim: async () => undefined },
		},
		caches: {
			keys: async () => [...stores.keys()],
			delete: async (name: string) => stores.delete(name),
			open: async (name: string) => {
				const store = stores.get(name) ?? new Map<string, Response>();
				stores.set(name, store);
				return {
					put: async (key: string | FakeRequest, response: Response) => {
						store.set(keyOf(key), response);
					},
					addAll: async () => undefined,
				};
			},
			match: async (
				key: string | FakeRequest,
				options?: { cacheName?: string },
			) => {
				const names = options?.cacheName
					? [options.cacheName]
					: [...stores.keys()];
				for (const name of names) {
					const hit = stores.get(name)?.get(keyOf(key));
					if (hit) return hit;
				}
				return undefined;
			},
		},
		fetch: (request: FakeRequest) => {
			fetched.push(request.url);
			return network(request.url);
		},
	});
	runInContext(source, context);
	const sw = context as unknown as {
		strategyFor(url: URL, method: string, mode: string, origin: string): string;
		isHashedAsset(pathname: string): boolean;
		staleCacheNames(keys: string[], current: string): string[];
	};

	/** fetch イベントを流し、SW が返した応答（横取りしなければ undefined）と保存の完了を待つ。 */
	async function dispatch(path: string, mode = "no-cors") {
		const waits: Promise<unknown>[] = [];
		// respondWith（クロージャ）で代入するので、宣言の型で絞り込まれないよう as で型を付ける。
		let responded = undefined as Promise<Response> | undefined;
		const event: FetchEvent = {
			request: { url: new URL(path, ORIGIN).href, method: "GET", mode },
			respondWith: (response) => {
				responded = response;
			},
			waitUntil: (promise) => waits.push(promise),
		};
		listeners.get("fetch")?.(event);
		const response = await responded;
		await Promise.all(waits);
		return response;
	}

	return { sw, stores, fetched, dispatch };
}

/** ブラウザの fetch が返す同一オリジンの応答（type が basic）。 */
function basicResponse(body: string, contentType = "text/plain") {
	const response = new Response(body, {
		headers: { "content-type": contentType },
	});
	Object.defineProperty(response, "type", { value: "basic" });
	return response;
}

describe("sw.js strategyFor", () => {
	const { sw } = loadWorker(async () => basicResponse(""));
	const strategy = (path: string, mode = "no-cors", method = "GET") =>
		sw.strategyFor(new URL(path, ORIGIN), method, mode, ORIGIN);

	it("serves hashed build assets cache-first", () => {
		assert.equal(strategy("/assets/index-BIDAdKj3.js"), "cache-first");
		assert.equal(strategy("/assets/ChatPage-a1b2c3d4_e.css"), "cache-first");
	});

	it("leaves the onnxruntime wasm to the HTTP cache", () => {
		assert.equal(
			strategy("/assets/ort-wasm-simd-threaded.asyncify-Cx1y2z3W.wasm"),
			"bypass",
		);
	});

	it("revalidates unhashed assets in the background", () => {
		assert.equal(strategy("/manifest.webmanifest"), "stale-while-revalidate");
		assert.equal(strategy("/icons/app-icon.svg"), "stale-while-revalidate");
	});

	it("goes network-first for navigations", () => {
		assert.equal(strategy("/chat?from=notes", "navigate"), "navigate");
	});

	it("never intercepts the API, models, Android app, admin or other origins", () => {
		for (const path of [
			"/api/client/chat",
			"/tts-models/v1/model.onnx",
			"/android/agent-desk.apk",
			"/manage/",
			"/login?returnTo=/",
			"/admin/bots",
			"https://fonts.example/font.woff2",
		])
			assert.equal(strategy(path, "navigate"), "bypass", path);
		assert.equal(
			strategy("/assets/index-BIDAdKj3.js", "cors", "POST"),
			"bypass",
		);
	});

	it("only treats Vite's hashed names as hashed", () => {
		assert.equal(sw.isHashedAsset("/assets/index-BIDAdKj3.js"), true);
		assert.equal(sw.isHashedAsset("/assets/logo.svg"), false);
		assert.equal(sw.isHashedAsset("/assets/a-short.js"), false);
		assert.equal(sw.isHashedAsset("/icons/app-BIDAdKj3.svg"), false);
	});

	it("deletes every cache except the current build's", () => {
		assert.deepEqual(
			sw.staleCacheNames(
				["agent-desk-v3", "agent-desk-abc", "agent-desk-def"],
				"agent-desk-def",
			),
			["agent-desk-v3", "agent-desk-abc"],
		);
	});
});

describe("sw.js fetch handler", () => {
	it("does not refetch a hashed asset once it is cached", async () => {
		const worker = loadWorker(async () => basicResponse("chunk"));
		const first = await worker.dispatch("/assets/index-BIDAdKj3.js");
		assert.equal(await first?.text(), "chunk");
		const second = await worker.dispatch("/assets/index-BIDAdKj3.js");
		assert.equal(await second?.text(), "chunk");
		assert.equal(worker.fetched.length, 1);
	});

	it("does not cache failed asset responses", async () => {
		const worker = loadWorker(
			async () => new Response("missing", { status: 404 }),
		);
		await worker.dispatch("/assets/index-BIDAdKj3.js");
		await worker.dispatch("/assets/index-BIDAdKj3.js");
		assert.equal(worker.fetched.length, 2);
	});

	it("keeps a single shell entry for navigations and serves it offline", async () => {
		let online = true;
		const worker = loadWorker(async () => {
			if (!online) throw new TypeError("offline");
			return basicResponse("<html>shell</html>", "text/html; charset=utf-8");
		});
		await worker.dispatch("/chat", "navigate");
		await worker.dispatch("/todo?filter=open", "navigate");
		await worker.dispatch("/calendar", "navigate");
		const entries = [...worker.stores.values()].flatMap((store) => [
			...store.keys(),
		]);
		assert.deepEqual(entries, [`${ORIGIN}/`]);

		online = false;
		const offline = await worker.dispatch("/settings", "navigate");
		assert.equal(await offline?.text(), "<html>shell</html>");
	});

	it("does not store error pages as the shell", async () => {
		const worker = loadWorker(
			async () =>
				new Response("oops", {
					status: 500,
					headers: { "content-type": "text/html" },
				}),
		);
		await worker.dispatch("/chat", "navigate");
		assert.equal(
			[...worker.stores.values()].reduce((n, store) => n + store.size, 0),
			0,
		);
	});

	it("serves cached unhashed assets while refreshing them", async () => {
		let version = 1;
		const worker = loadWorker(async () => basicResponse(`v${version}`));
		await worker.dispatch("/manifest.webmanifest");
		version = 2;
		const stale = await worker.dispatch("/manifest.webmanifest");
		assert.equal(await stale?.text(), "v1");
		const fresh = await worker.dispatch("/manifest.webmanifest");
		assert.equal(await fresh?.text(), "v2");
	});

	it("lets the browser handle wasm without touching Cache Storage", async () => {
		const worker = loadWorker(async () => basicResponse("wasm"));
		const response = await worker.dispatch(
			"/assets/ort-wasm-simd-threaded.asyncify-Cx1y2z3W.wasm",
		);
		assert.equal(response, undefined);
		assert.equal(worker.fetched.length, 0);
	});
});
