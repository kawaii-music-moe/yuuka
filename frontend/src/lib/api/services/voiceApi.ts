// voiceApi — crates/yuuka-client-api/src/voices.rs（Bot の読み上げの声）と tts_proxy.rs（サーバーでの音声生成）に対応。
// 声の保存は Bot を管理できる人（作成者・管理者）だけが行える。サーバーは botId を query でしか読まないので、
// 選択中 Bot を明示して query で渡す（scope:'user'。JSON body に botId を混ぜない）。
// 声を作る・試聴する音声生成は `/api/client/tts/*`（ログイン済みなら使える・未設定なら 404）を使う。
import { api } from "../client";
import { ApiError } from "../errors";
import type { BotVoice, BotVoicePatch, NewBotVoice } from "../types";

const voicePath = (id: string) => `/api/bots/voices/${encodeURIComponent(id)}`;
const opts = (botId: string) => ({ scope: "user" as const, query: { botId } });

/** 話者条件（声の特徴）。`state` は f32 の tokens × 768。 */
export interface SpeakerCondition {
	state: Float32Array;
	mask: boolean[];
}

/** 読み上げる声。保存した声・作ったばかりの声は話者条件を、特徴から作る声はキャプションと番号を渡す。 */
export type SpeakVoice =
	| { kind: "design"; caption: string; voiceSeed: number }
	| { kind: "clone"; caption: string; key: string; speaker: SpeakerCondition };

/**
 * 話者条件を作ったモデルの系統（`clients/pwa/src/voice/voiceStore.ts` の `SPEAKER_MODEL` と同じ値）。
 * サーバーの音声生成は PWA と同じ話者エンコーダで作るので、保存する声にはこの値を付ける。
 */
export const SPEAKER_MODEL = "irodori-v4.1-small-mf";

const TTS = "/api/client/tts";
/** サーバーで声を作る・読み上げる音声の形（16 bit PCM・48 kHz モノラル）。 */
export const TTS_SAMPLE_RATE = 48000;
/** サーバーに送る声のサンプルの上限（秒）。本体の本文上限に収まる長さ。 */
export const SERVER_SAMPLE_MAX_SECONDS = 60;

export function toBase64(bytes: Uint8Array): string {
	let binary = "";
	for (let i = 0; i < bytes.length; i += 0x8000)
		binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
	return btoa(binary);
}

export function fromBase64(text: string): Uint8Array {
	return Uint8Array.from(atob(text), (c) => c.charCodeAt(0));
}

/** 話者条件の本体を base64 にする（保存・読み上げの要求用）。 */
export function stateToBase64(state: Float32Array): string {
	return toBase64(
		new Uint8Array(state.buffer, state.byteOffset, state.byteLength),
	);
}

/** -1〜1 の音声を 16 bit PCM（リトルエンディアン）にする。範囲外は切り詰める。 */
export function floatToPcm16(samples: Float32Array): Uint8Array {
	const out = new Uint8Array(samples.length * 2);
	const view = new DataView(out.buffer);
	for (let i = 0; i < samples.length; i++) {
		const v = Math.max(-1, Math.min(1, samples[i]));
		view.setInt16(i * 2, Math.round(v * 0x7fff), true);
	}
	return out;
}

/** 16 bit PCM（リトルエンディアン）を -1〜1 の音声にする。半端な 1 バイトは捨てる。 */
export function pcm16ToFloat(bytes: Uint8Array): Float32Array {
	const count = Math.floor(bytes.length / 2);
	const view = new DataView(bytes.buffer, bytes.byteOffset, count * 2);
	const out = new Float32Array(count);
	for (let i = 0; i < count; i++) out[i] = view.getInt16(i * 2, true) / 0x8000;
	return out;
}

async function ttsFailure(res: Response, fallback: string): Promise<ApiError> {
	const body = (await res.json().catch(() => ({}))) as { message?: string };
	return new ApiError(
		res.status,
		body.message ?? `${fallback}（${res.status}）`,
	);
}

async function ttsPost(path: string, body: unknown): Promise<Response> {
	return fetch(new URL(`${TTS}/${path}`, location.origin), {
		method: "POST",
		credentials: "same-origin",
		headers: { "Content-Type": "application/json" },
		body: JSON.stringify(body),
	});
}

async function speakerFrom(res: Response): Promise<SpeakerCondition> {
	if (!res.ok) throw await ttsFailure(res, "サーバーで声を作れませんでした");
	const body = (await res.json()) as { stateBase64: string; mask: boolean[] };
	const bytes = fromBase64(body.stateBase64);
	return {
		state: new Float32Array(
			bytes.buffer,
			bytes.byteOffset,
			bytes.byteLength / 4,
		),
		mask: body.mask,
	};
}

/** 読み上げ要求の body（音声生成サーバーの `POST /speak` の形・`clients/pwa/server/tts/wire.ts`）。 */
export function speakBody(text: string, voice: SpeakVoice) {
	return {
		text,
		voice:
			voice.kind === "design"
				? voice
				: {
						kind: "clone",
						caption: voice.caption,
						key: voice.key,
						// 管理画面の試聴はたまにしか使わないので、毎回話者条件を付けて送る（428 の送り直しを省く）。
						stateBase64: stateToBase64(voice.speaker.state),
						mask: voice.speaker.mask,
					},
		seed: 0,
		durationScale: 1,
	};
}

export const voiceApi = {
	/** GET /api/bots/voices?botId= → その Bot の声（作成順・本体なし） */
	list: (botId: string) => api.get<BotVoice[]>("/api/bots/voices", opts(botId)),

	/** POST /api/bots/voices?botId= */
	create: (botId: string, voice: NewBotVoice) =>
		api.post<BotVoice>("/api/bots/voices", voice, opts(botId)),

	/** PATCH /api/bots/voices/:id?botId=（`active: true` で読み上げに使う声にする） */
	update: (botId: string, id: string, patch: BotVoicePatch) =>
		api.patch<BotVoice>(voicePath(id), patch, opts(botId)),

	/** DELETE /api/bots/voices/:id?botId= */
	remove: (botId: string, id: string) =>
		api.del<unknown>(voicePath(id), opts(botId)),

	/** GET /api/bots/voices/:id/state?botId= → 話者条件の本体（試聴用） */
	async speaker(botId: string, voice: BotVoice): Promise<SpeakerCondition> {
		const url = new URL(`${voicePath(voice.id)}/state`, location.origin);
		url.searchParams.set("botId", botId);
		const res = await fetch(url, { credentials: "same-origin" });
		if (!res.ok) throw await ttsFailure(res, "声を読み込めませんでした");
		return {
			state: new Float32Array(await res.arrayBuffer()),
			mask: voice.mask,
		};
	},

	/** サーバーでの音声生成が使えるか（`TTS_SERVER_URL` が設定され、音声生成サーバーが動いているか）。 */
	async ttsAvailable(): Promise<boolean> {
		try {
			const res = await fetch(new URL(`${TTS}/status`, location.origin), {
				credentials: "same-origin",
			});
			return res.ok;
		} catch {
			return false;
		}
	},

	/** 特徴（キャプション）と声の番号から話者条件を作る。 */
	design: async (caption: string, voiceSeed: number) =>
		speakerFrom(await ttsPost("design", { caption, voiceSeed })),

	/** 声のサンプル（48 kHz モノラル）から話者条件を作る。長いサンプルは先頭だけ使う。 */
	clone: async (mono48k: Float32Array) =>
		speakerFrom(
			await ttsPost("clone", {
				pcmBase64: toBase64(
					floatToPcm16(
						mono48k.subarray(0, SERVER_SAMPLE_MAX_SECONDS * TTS_SAMPLE_RATE),
					),
				),
			}),
		),

	/** 文を読み上げた音声（48 kHz モノラル）を、生成し終えてからまとめて返す。 */
	async speak(text: string, voice: SpeakVoice): Promise<Float32Array> {
		const res = await ttsPost("speak", speakBody(text, voice));
		if (!res.ok)
			throw await ttsFailure(res, "サーバーで音声を作れませんでした");
		return pcm16ToFloat(new Uint8Array(await res.arrayBuffer()));
	},
};
