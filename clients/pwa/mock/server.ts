import { createReadStream } from "node:fs";
import { stat } from "node:fs/promises";
import { createServer, request as httpRequest } from "node:http";
import path from "node:path";
import { deflateSync } from "node:zlib";
import type { ChatMessage, NewVoice, Voice } from "../src/api/contracts";
import { DEFAULT_GEMINI_MODEL, GEMINI_MODELS } from "../src/api/models";

let settings = {
	googleConnected: true,
	googleAccount: "agent@example.com",
	model: DEFAULT_GEMINI_MODEL as string,
	persona: "簡潔で、先回りして支援するパーソナルエージェント。",
};
let note = {
	id: "shared-note",
	title: "共有ノート",
	body: "# 今週の方針\n\n- 平日の予定は朝に確認する\n- 支出は当日中に記録する",
	updatedAt: new Date().toISOString(),
};
const todos = [
	{
		id: "1",
		title: "今週の買い物リストを整理",
		dueDate: "2026-08-14",
		completed: false,
		list: "個人",
	},
	{
		id: "2",
		title: "定例資料を確認",
		dueDate: "2026-08-13",
		completed: false,
		list: "仕事",
	},
	{ id: "3", title: "電気料金を支払う", completed: true, list: "個人" },
];
const transactions = [
	{
		id: "1",
		date: "2026-08-12",
		category: "食費",
		description: "スーパーマーケット",
		amount: 4280,
		kind: "expense",
	},
	{
		id: "2",
		date: "2026-08-10",
		category: "交通",
		description: "交通系IC",
		amount: 1500,
		kind: "expense",
	},
	{
		id: "3",
		date: "2026-08-01",
		category: "給与",
		description: "給与",
		amount: 320000,
		kind: "income",
	},
];
const events = [
	{
		id: "1",
		title: "チーム定例",
		startsAt: "2026-08-13T10:00:00+09:00",
		endsAt: "2026-08-13T11:00:00+09:00",
		calendar: "仕事",
		color: "#126a57",
	},
	{
		id: "2",
		title: "歯科検診",
		startsAt: "2026-08-15T15:30:00+09:00",
		endsAt: "2026-08-15T16:30:00+09:00",
		calendar: "個人",
		color: "#ad5f00",
	},
	// 本番と同じく calendar に生の Google カレンダー ID、calendarName に表示名が入るケース。
	{
		id: "3",
		title: "IV AKIHABARA (仕事)",
		startsAt: "2026-08-13T23:00:00+09:00",
		endsAt: "2026-08-14T05:00:00+09:00",
		calendar:
			"8fd1586a3fe4629dc96574b5220ceede3128a4ef749b8e5891cb6682d4e7eab0@group.calendar.google.com",
		calendarName: "Google カレンダー",
		color: "#155eef",
	},
	{
		id: "4",
		title: "Stella出勤",
		startsAt: "2026-08-20T12:00:00+09:00",
		endsAt: "2026-08-20T18:00:00+09:00",
		calendar:
			"8fd1586a3fe4629dc96574b5220ceede3128a4ef749b8e5891cb6682d4e7eab0@group.calendar.google.com",
		calendarName: "Google カレンダー",
		color: "#155eef",
	},
];
// 本番と同じ契約（issue #41）: 送信は 202 `{status:'pending', sinceId}` を即返し、応答はバックグラウンドで
// 生成される。クライアントは GET /api/client/chat/messages を sinceId 起点でポーリングする。
// id は本番の `message_logs.id` と同じ「文字列化した連番」（クライアントは数値として比較する）。
let chatSeq = 1;
const localDay = (value: Date) =>
	`${value.getFullYear()}-${String(value.getMonth() + 1).padStart(2, "0")}-${String(value.getDate()).padStart(2, "0")}`;
const nextChatId = () => String(++chatSeq);
const chatMessages: ChatMessage[] = [
	{
		id: "1",
		role: "agent",
		content:
			"こんにちは。今日の予定と未完了タスクを確認できます。\n\n- 必要なら、タスクや家計をこのまま追加できます。\n- 詳細は下の参照から開けます。\n- 「グラフ」と送るとグラフ画像とファイル付きの返信、「家計」「予定」でリッチな埋め込み付きの返信、「エラー」で失敗時の終端応答を試せます。",
		createdAt: "2026-08-13T08:30:00+09:00",
		references: [
			{
				type: "calendar",
				title: "今日の予定",
				description: "チーム定例 10:00 — 11:00",
				href: "/calendar",
				meta: "カレンダー",
			},
			{
				type: "todo",
				title: "未完了タスク",
				description: "2 件のタスクが残っています",
				href: "/todo",
				meta: "タスク",
			},
		],
	},
];
// 応答生成の擬似遅延（ペンディング表示・ポーリングの確認用）。`MOCK_CHAT_DELAY_MS` で変更できる。
const chatDelayMs = Number(process.env.MOCK_CHAT_DELAY_MS ?? 2500);
// 同一ユーザーの同時ターンは 409（本番の InFlightTurns と同じ挙動）。
let turnInFlight = false;
// 応答を返すタイマー（送信の取り消しで止める）。
let pendingTurn: ReturnType<typeof setTimeout> | undefined;

// デイリータイムライン（本番は `/api/timeline/*`・`{ success, ... }` の封筒）。モックでは Bot で分けずメモリに置く。
type MockPlan = {
	id: number;
	date: string;
	start_time: string | null;
	end_time: string | null;
	type: string;
	title: string;
	description: string | null;
	transit_from: string | null;
	transit_to: string | null;
	transit_line: string | null;
};
type MockRecord = {
	id: number;
	date: string;
	recorded_at: string;
	type: string;
	title: string | null;
	content: string | null;
	amount: number | null;
	expense_category: string | null;
	media_path: string | null;
	media_type: string | null;
	location: string | null;
};
let timelineSeq = 0;
const timelinePlans: MockPlan[] = [
	{
		id: ++timelineSeq,
		date: localDay(new Date()),
		start_time: "09:00",
		end_time: "10:00",
		type: "event",
		title: "朝のミーティング",
		description: null,
		transit_from: null,
		transit_to: null,
		transit_line: null,
	},
];
const timelineRecords: MockRecord[] = [];
const orNull = (value: unknown) =>
	typeof value === "string" && value.trim() ? value.trim() : null;

// 添付ファイルのモック用に、依存なしで小さな PNG（グラデーションのバナー）を生成する。
const crcTable = Array.from({ length: 256 }, (_, n) => {
	let c = n;
	for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
	return c >>> 0;
});
const crc32 = (buf: Buffer) => {
	let c = 0xffffffff;
	for (const byte of buf) c = (crcTable[(c ^ byte) & 0xff] ?? 0) ^ (c >>> 8);
	return (c ^ 0xffffffff) >>> 0;
};
const pngChunk = (type: string, data: Buffer) => {
	const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
	const out = Buffer.alloc(body.length + 8);
	out.writeUInt32BE(data.length, 0);
	body.copy(out, 4);
	out.writeUInt32BE(crc32(body), body.length + 4);
	return out;
};
function gradientPng(width: number, height: number) {
	const raw = Buffer.alloc((width * 3 + 1) * height);
	for (let y = 0; y < height; y++)
		for (let x = 0; x < width; x++) {
			const o = y * (width * 3 + 1) + 1 + x * 3;
			raw[o] = Math.round((x / width) * 255);
			raw[o + 1] = Math.round((y / height) * 200);
			raw[o + 2] = 200;
		}
	const header = Buffer.alloc(13);
	header.writeUInt32BE(width, 0);
	header.writeUInt32BE(height, 4);
	header.writeUInt8(8, 8);
	header.writeUInt8(2, 9);
	return Buffer.concat([
		Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
		pngChunk("IHDR", header),
		pngChunk("IDAT", deflateSync(raw)),
		pngChunk("IEND", Buffer.alloc(0)),
	]);
}
const attachments: Record<
	string,
	{ name: string; mimeType: string; bytes: Buffer }
> = {
	"1": {
		name: "attachment.png",
		mimeType: "image/png",
		bytes: gradientPng(360, 140),
	},
	"2": {
		name: "attachment.bin",
		mimeType: "application/octet-stream",
		bytes: Buffer.from("mock binary attachment\n"),
	},
};

function buildReply(content: string): Omit<ChatMessage, "id" | "createdAt"> {
	if (/エラー/.test(content))
		return {
			role: "agent",
			content: "⚠️ 応答の生成中にエラーが発生しました。もう一度お試しください。",
		};
	if (/グラフ|チャート|ファイル/.test(content))
		return {
			role: "agent",
			content: "グラフを作成しました。画像とファイルを添付します。",
			embeds: [
				{
					title: "今月の支出（カテゴリ別）",
					description: "食費が**最大**で、全体の 45% を占めています。",
					color: 0x155eef,
					fields: [
						{ name: "食費", value: "¥4,280", inline: true },
						{ name: "交通", value: "¥1,500", inline: true },
						{ name: "備考", value: "詳細は下のファイルを参照", inline: false },
					],
					footer: "Agent Desk",
				},
			],
			files: [
				{
					id: "1",
					name: "attachment.png",
					mimeType: "image/png",
					url: "/api/client/chat/attachments/1",
				},
				{
					id: "2",
					name: "attachment.bin",
					mimeType: "application/octet-stream",
					url: "/api/client/chat/attachments/2",
				},
			],
		};
	if (/家計|支出|収入|お金/.test(content))
		return {
			role: "agent",
			content:
				"家計の状況を確認しました。現在の支出は **¥5,780** です。詳細は参照カードから開けます。",
			embeds: [
				{
					title: "今月の家計",
					color: 0x12b76a,
					fields: [
						{ name: "支出", value: "¥5,780", inline: true },
						{ name: "収入", value: "¥320,000", inline: true },
					],
					footer: "2026-08",
				},
			],
			references: [
				{
					type: "finance",
					title: "今月の家計",
					description: "支出 ¥5,780 / 収入 ¥320,000",
					href: "/finance",
					meta: "家計",
				},
			],
		};
	if (/予定|カレンダー/.test(content))
		return {
			role: "agent",
			content: "予定を確認しました。次の予定は **チーム定例** です。",
			embeds: [
				{
					title: "チーム定例",
					description: "10:00 — 11:00",
					color: 0xad5f00,
					footer: "仕事",
				},
			],
			references: [
				{
					type: "calendar",
					title: "今週の予定",
					description: "予定をカレンダーで確認",
					href: "/calendar",
					meta: "カレンダー",
				},
			],
		};
	return {
		role: "agent",
		content:
			"承知しました。必要に応じて、関連する記録を下の参照カードから確認できます。",
		references: [
			{
				type: "note",
				title: "共有ノート",
				description: "エージェントと共通の前提を編集",
				href: "/notes",
				meta: "ノート",
			},
		],
	};
}
// 音声モデル（本番は Rust が data/tts-models を配信する）。MOCK_TTS_MODELS_DIR に
// tools/irodori-onnx/package.py の出力先を指定すると、モックでも音声画面で読み上げを試せる。
async function serveTtsModel(
	res: import("node:http").ServerResponse,
	pathname: string,
) {
	const root = process.env.MOCK_TTS_MODELS_DIR
		? path.resolve(process.env.MOCK_TTS_MODELS_DIR)
		: undefined;
	const file =
		root &&
		path.resolve(
			root,
			decodeURIComponent(pathname.slice("/tts-models/".length)),
		);
	const info = file?.startsWith(root + path.sep)
		? await stat(file).catch(() => undefined)
		: undefined;
	if (!file || !info?.isFile()) {
		res.writeHead(404);
		return res.end();
	}
	res.writeHead(200, {
		"content-type": file.endsWith(".json")
			? "application/json"
			: "application/octet-stream",
		"content-length": String(info.size),
	});
	createReadStream(file).pipe(res);
}
function proxyTts(
	req: import("node:http").IncomingMessage,
	res: import("node:http").ServerResponse,
	path: string,
) {
	const target = new URL(
		path,
		process.env.MOCK_TTS_SERVER ?? "http://127.0.0.1:3410",
	);
	const upstream = httpRequest(
		target,
		{
			method: req.method,
			headers: {
				"content-type": req.headers["content-type"] ?? "application/json",
			},
		},
		(r) => {
			res.writeHead(r.statusCode ?? 502, {
				"content-type": r.headers["content-type"] ?? "application/octet-stream",
				...(r.headers["x-sample-rate"]
					? { "x-sample-rate": r.headers["x-sample-rate"] }
					: {}),
			});
			r.pipe(res);
		},
	);
	upstream.on("error", () => {
		if (!res.headersSent)
			json(
				res,
				{
					message:
						"サーバーでの音声生成を使えません（音声生成サーバーが動いていません）",
				},
				503,
			);
	});
	req.pipe(upstream);
}
type MockVoice = Omit<Voice, "id"> & { id: string; state: Buffer };
const voices: MockVoice[] = [];
let voiceSeq = 0;
const voiceView = ({ state: _state, ...view }: MockVoice) => view;
async function handleVoices(
	req: import("node:http").IncomingMessage,
	res: import("node:http").ServerResponse,
	pathname: string,
) {
	const [, id, sub] =
		pathname.match(/^\/api\/client\/voices(?:\/([^/]+))?(?:\/(state))?$/) ?? [];
	const voice = id ? voices.find((v) => v.id === id) : undefined;
	if (!id && req.method === "GET") return json(res, voices.map(voiceView));
	if (!id && req.method === "POST") {
		const { stateBase64, ...meta } = (await read(req)) as NewVoice;
		const state = Buffer.from(stateBase64, "base64");
		if (!meta.name?.trim() || state.length !== meta.mask.length * 768 * 4)
			return json(res, { message: "声のデータが不正です" }, 400);
		const now = new Date().toISOString();
		const created: MockVoice = {
			...meta,
			name: meta.name.trim(),
			id: String(++voiceSeq),
			tokens: meta.mask.length,
			createdAt: now,
			updatedAt: now,
			state,
		};
		voices.push(created);
		return json(res, voiceView(created), 201);
	}
	if (!voice) return json(res, { message: "voice not found" }, 404);
	if (sub === "state" && req.method === "GET") {
		res.writeHead(200, { "content-type": "application/octet-stream" });
		return res.end(voice.state);
	}
	if (req.method === "PATCH") {
		const patch = (await read(req)) as Partial<Pick<Voice, "name" | "caption">>;
		Object.assign(
			voice,
			patch.name !== undefined ? { name: patch.name.trim() } : {},
			patch.caption !== undefined ? { caption: patch.caption.trim() } : {},
			{ updatedAt: new Date().toISOString() },
		);
		return json(res, voiceView(voice));
	}
	if (req.method === "DELETE") {
		voices.splice(voices.indexOf(voice), 1);
		res.writeHead(204);
		return res.end();
	}
	return json(res, { message: "Not found" }, 404);
}
const json = (
	res: import("node:http").ServerResponse,
	body: unknown,
	status = 200,
	headers: Record<string, string> = {},
) => {
	res.writeHead(status, {
		"content-type": "application/json",
		"access-control-allow-origin": "*",
		...headers,
	});
	res.end(JSON.stringify(body));
};
const read = async (req: import("node:http").IncomingMessage) => {
	let body = "";
	for await (const c of req) body += c;
	return body ? JSON.parse(body) : {};
};

createServer(async (req, res) => {
	if (req.method === "OPTIONS") {
		res.writeHead(204, {
			"access-control-allow-origin": "*",
			"access-control-allow-methods": "GET,POST,PUT,PATCH,OPTIONS",
			"access-control-allow-headers": "content-type",
		});
		return res.end();
	}
	const url = new URL(req.url ?? "/", "http://localhost:8787");
	if (req.method === "GET" && url.pathname.startsWith("/tts-models/"))
		return serveTtsModel(res, url.pathname);
	const hasSession =
		req.headers.cookie?.includes("yuuka-mock-session=admin") ?? false;
	// ログインは OIDC プロバイダーに一本化されている。モックでは認可画面を挟まず、そのまま admin でログイン済みにして戻す。
	if (req.method === "GET" && url.pathname === "/api/auth/oidc/start") {
		res.writeHead(302, {
			location: "/",
			"Set-Cookie": "yuuka-mock-session=admin; Path=/; SameSite=Lax",
		});
		return res.end();
	}
	if (req.method === "POST" && url.pathname === "/api/logout")
		return json(res, { success: true }, 200, {
			"Set-Cookie": "yuuka-mock-session=; Path=/; Max-Age=0",
		});
	if (req.method === "GET" && url.pathname === "/api/me") {
		if (!hasSession) return json(res, { message: "Unauthorized" }, 401);
		// Keep this response compatible with the production authentication API.
		// The administration UI relies on `success`, while the Client consumes `user`.
		return json(res, {
			success: true,
			user: { discordId: "admin", username: "admin", role: "admin" },
		});
	}
	// The administration application verifies that the system bot already has a
	// token immediately after an admin signs in. The mock represents a ready-to-
	// use development environment, so it must report that prerequisite as met.
	if (req.method === "GET" && url.pathname === "/api/bots") {
		if (!hasSession)
			return json(res, { success: false, message: "Unauthorized" }, 401);
		return json(res, {
			success: true,
			bots: [
				{
					id: "system_default",
					name: "既定の秘書",
					preset: "secretary",
					has_token: true,
					is_system_default: true,
					discord_username: "yuuka-mock",
				},
				{
					// PWA が扱うエージェント（システム Bot は候補に出ない・モックのデータは Bot で分けない）。
					id: "bot_mock_assistant",
					name: "アシスタント",
					preset: "mcp_assistant",
					has_token: false,
					is_system_default: false,
					discord_username: null,
				},
			],
		});
	}
	// PWA routes are namespaced in production. Keeping the legacy aliases makes
	// this mock useful for the existing administration UI during its migration.
	const apiPath = url.pathname.replace(
		/^\/api\/(?:pwa|client)(?=\/|$)/,
		"/api",
	);
	if (req.method === "GET" && apiPath === "/api/status")
		return json(res, {
			status: "ok",
			service: "agent-mock",
			checkedAt: new Date().toISOString(),
		});
	// サーバーでの音声生成（本番は Rust が TTS_SERVER_URL へ中継する）。MOCK_TTS_SERVER（既定 127.0.0.1:3410）の
	// `npm run tts-server` へそのまま流す。動いていなければ 503（PWA は標準の読み上げにする）。
	if (url.pathname.startsWith("/api/client/tts/"))
		return proxyTts(req, res, url.pathname.slice("/api/client/tts".length));
	// 音声チャットの声（本番と同じく botId を取らない・本人のもの）。モックではメモリに置く。
	if (
		url.pathname === "/api/client/voices" ||
		url.pathname.startsWith("/api/client/voices/")
	)
		return handleVoices(req, res, url.pathname);
	// 本番と同じく、`/api/client/*` はエージェント（botId）必須。未指定・システム Bot は 403（モックのデータは Bot で分けない）。
	if (
		url.pathname.startsWith("/api/client/") &&
		!url.pathname.startsWith("/api/client/chat/attachments/")
	) {
		const botId = url.searchParams.get("botId")?.trim();
		if (!botId || botId === "system_default")
			return json(res, { message: "agent required" }, 403);
	}
	if (req.method === "GET" && url.pathname === "/api/settings/google/oauth/url")
		return json(res, {
			success: true,
			url: "https://example.com/google-authorize",
		});
	if (apiPath === "/api/settings") {
		if (req.method === "PUT") {
			// 本番（PUT /api/client/settings）と同じ契約: model は許可リスト外なら 400、persona のみ更新でき、
			// それ以外のキー（旧クライアントが送る maxTokens / temperature、googleConnected 等）は無視する。
			const body = await read(req);
			const requested = typeof body.model === "string" ? body.model.trim() : "";
			if (
				requested &&
				!(GEMINI_MODELS as readonly string[]).includes(requested)
			)
				return json(
					res,
					{ message: `model must be one of: ${GEMINI_MODELS.join(", ")}` },
					400,
				);
			settings = {
				...settings,
				model: requested || settings.model,
				persona:
					typeof body.persona === "string" ? body.persona : settings.persona,
			};
		}
		return json(res, settings);
	}
	if (req.method === "POST" && apiPath === "/api/integrations/google/authorize")
		return json(res, {
			authorizationUrl: "https://example.com/google-authorize",
		});
	if (apiPath === "/api/shared-note") {
		if (req.method === "PUT")
			note = {
				...note,
				...(await read(req)),
				updatedAt: new Date().toISOString(),
			};
		return json(res, note);
	}
	if (apiPath === "/api/todos") {
		if (req.method === "POST") {
			const todo = {
				...(await read(req)),
				id: crypto.randomUUID(),
				completed: false,
			};
			todos.unshift(todo);
			return json(res, todo, 201);
		}
		return json(res, todos);
	}
	if (req.method === "PATCH" && apiPath.startsWith("/api/todos/")) {
		const id = apiPath.split("/").pop();
		const todo = todos.find((item) => item.id === id);
		if (!todo) return json(res, { message: "Not found" }, 404);
		Object.assign(todo, await read(req));
		return json(res, todo);
	}
	if (apiPath === "/api/calendar/events") {
		if (req.method === "POST") {
			// 本番と同じ契約: ローカル暦の YYYY-MM-DDTHH:MM を受け、UTC ISO の CalendarEvent を 201 で返す。
			const { title, startsAt, endsAt } = await read(req);
			if (
				typeof title !== "string" ||
				!title.trim() ||
				typeof startsAt !== "string" ||
				!startsAt
			)
				return json(res, { message: "title and startsAt are required" }, 400);
			const start = new Date(startsAt).toISOString();
			const event = {
				id: crypto.randomUUID(),
				title: title.trim(),
				startsAt: start,
				endsAt: endsAt ? new Date(endsAt).toISOString() : start,
				calendar: "Personal",
				calendarName: "Personal",
				color: "#155eef",
			};
			events.push(event);
			return json(res, event, 201);
		}
		return json(res, events);
	}
	if (req.method === "GET" && apiPath === "/api/finance/summary") {
		const income = transactions
			.filter((x) => x.kind === "income")
			.reduce((n, x) => n + x.amount, 0);
		const expense = transactions
			.filter((x) => x.kind === "expense")
			.reduce((n, x) => n + x.amount, 0);
		return json(res, {
			income,
			expense,
			balance: income - expense,
			month: url.searchParams.get("month"),
		});
	}
	if (req.method === "POST" && apiPath === "/api/finance/receipt") {
		// 本番と同じ契約: 読み取った下書きを返すだけで登録はしない。
		const { imageBase64, mimeType } = await read(req);
		if (!imageBase64 || !mimeType)
			return json(
				res,
				{ message: "画像データ(base64)とMIMEタイプが必要です。" },
				400,
			);
		return json(res, {
			date: new Date().toISOString().slice(0, 10),
			kind: "expense",
			category: "食費",
			description: "サミット: 卵, 牛乳",
			amount: 1280,
		});
	}
	if (apiPath === "/api/finance/transactions") {
		if (req.method === "POST") {
			const entry = { ...(await read(req)), id: crypto.randomUUID() };
			transactions.unshift(entry);
			return json(res, entry, 201);
		}
		return json(res, transactions);
	}
	if (req.method === "GET" && apiPath.startsWith("/api/chat/attachments/")) {
		const file = attachments[apiPath.split("/").pop() ?? ""];
		if (!file) return json(res, { message: "Not found" }, 404);
		res.writeHead(200, {
			"content-type": file.mimeType,
			"content-disposition": `${file.mimeType.startsWith("image/") ? "inline" : "attachment"}; filename="${file.name}"`,
			"access-control-allow-origin": "*",
		});
		return res.end(file.bytes);
	}
	if (req.method === "POST" && apiPath === "/api/chat/cancel") {
		if (!turnInFlight) return json(res, { cancelled: false });
		clearTimeout(pendingTurn);
		chatMessages.push({
			id: nextChatId(),
			role: "agent",
			content: "送信を取り消しました。",
			createdAt: new Date().toISOString(),
		});
		turnInFlight = false;
		return json(res, { cancelled: true });
	}
	if (url.pathname.startsWith("/api/timeline/")) {
		const botId = url.searchParams.get("botId")?.trim();
		if (!botId || botId === "system_default")
			return json(res, { success: false, message: "agent required" }, 403);
		const path = url.pathname.slice("/api/timeline".length);
		const date = url.searchParams.get("date") ?? localDay(new Date());
		if (req.method === "GET" && path === "/day")
			return json(res, {
				success: true,
				blocks: timelinePlans
					.filter((plan) => plan.date === date)
					.sort((a, b) =>
						(a.start_time ?? "").localeCompare(b.start_time ?? ""),
					),
				records: timelineRecords.filter((record) => record.date === date),
			});
		if (req.method === "GET" && path === "/neighbors") {
			const days = [
				...new Set(
					[...timelinePlans, ...timelineRecords].map((item) => item.date),
				),
			].sort();
			return json(res, {
				success: true,
				prev: days.filter((day) => day < date).at(-1) ?? null,
				next: days.find((day) => day > date) ?? null,
			});
		}
		if (req.method === "POST") {
			const body = await read(req);
			if (path === "/plan" || path === "/plan/update") {
				const existing = timelinePlans.find((plan) => plan.id === body.id);
				if (path === "/plan/update" && !existing)
					return json(res, { success: false, message: "Not found" }, 404);
				const plan: MockPlan = {
					id: existing?.id ?? ++timelineSeq,
					date: body.date ?? existing?.date,
					start_time: orNull(body.startTime),
					end_time: orNull(body.endTime),
					type: body.type ?? existing?.type ?? "event",
					title: body.title ?? existing?.title ?? "",
					description: orNull(body.description),
					transit_from: orNull(body.transitFrom),
					transit_to: orNull(body.transitTo),
					transit_line: orNull(body.transitLine),
				};
				if (existing) Object.assign(existing, plan);
				else timelinePlans.push(plan);
				return json(res, { success: true, block: plan });
			}
			if (path === "/record" || path === "/media") {
				const record: MockRecord = {
					id: ++timelineSeq,
					date: body.date,
					recorded_at: `${body.date} ${new Date().toTimeString().slice(0, 8)}`,
					type: path === "/media" ? "media" : body.type,
					title: orNull(body.title),
					content: orNull(body.content),
					amount: typeof body.amount === "number" ? body.amount : null,
					expense_category: orNull(body.category),
					media_path: null,
					media_type: null,
					location: orNull(body.location),
				};
				timelineRecords.push(record);
				return json(res, { success: true, record });
			}
			if (path === "/plan/delete" || path === "/record/delete") {
				const list = path === "/plan/delete" ? timelinePlans : timelineRecords;
				const index = list.findIndex((item) => item.id === body.id);
				if (index >= 0) list.splice(index, 1);
				return json(res, { success: index >= 0 });
			}
		}
		return json(res, { success: false, message: "Not found" }, 404);
	}
	if (apiPath === "/api/chat/messages") {
		if (req.method === "POST") {
			// 本番と同じ契約: 本文が空でも添付（{ name, mimeType, dataBase64 }）があれば受け付け、添付は履歴の files に載せる。
			const { content = "", attachments: sent = [] } = await read(req);
			const text = typeof content === "string" ? content.trim() : "";
			if (!text && !sent.length)
				return json(res, { message: "content is required" }, 400);
			if (turnInFlight)
				return json(
					res,
					{
						message:
							"前のメッセージへの応答がまだ処理中です。応答が届いてから送信してください。",
					},
					409,
				);
			const sinceId = String(chatSeq);
			const files = (
				sent as { name: string; mimeType: string; dataBase64: string }[]
			).map((file) => {
				const id = String(Object.keys(attachments).length + 1);
				attachments[id] = {
					name: file.name,
					mimeType: file.mimeType,
					bytes: Buffer.from(file.dataBase64, "base64"),
				};
				return {
					id,
					name: file.name,
					mimeType: file.mimeType,
					url: `/api/client/chat/attachments/${id}`,
				};
			});
			chatMessages.push({
				id: nextChatId(),
				role: "user",
				content: text,
				createdAt: new Date().toISOString(),
				files,
			});
			turnInFlight = true;
			const prompt = text || `添付ファイル ${files.length} 件`;
			pendingTurn = setTimeout(() => {
				chatMessages.push({
					id: nextChatId(),
					createdAt: new Date().toISOString(),
					...buildReply(prompt),
				});
				turnInFlight = false;
			}, chatDelayMs);
			return json(res, { status: "pending", sinceId }, 202);
		}
		// 本番と同じく、既定は今日（ローカル暦日）の分・?date= でその日の分・?sinceId= で応答待ちの差分。
		const since = url.searchParams.get("sinceId");
		if (since)
			return json(
				res,
				chatMessages.filter((message) => Number(message.id) > Number(since)),
			);
		const day = url.searchParams.get("date") ?? localDay(new Date());
		return json(
			res,
			chatMessages.filter(
				(message) => localDay(new Date(message.createdAt)) === day,
			),
		);
	}
	if (req.method === "GET" && apiPath === "/api/chat/days") {
		const days = [
			...new Set(
				chatMessages.map((message) => localDay(new Date(message.createdAt))),
			),
		];
		return json(res, days.sort().reverse());
	}
	return json(res, { message: "Not found" }, 404);
}).listen(8787, () =>
	console.log("Mock API listening on http://localhost:8787"),
);
