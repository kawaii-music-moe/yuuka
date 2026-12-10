/**
 * 読み上げの声の読み込み。声は Bot ごとにサーバーに保存され（管理画面の Bot の「声」で作って選ぶ）、PWA は
 * 選択中エージェントの声を `/api/client/voice` で読む。話者条件の本体はこの端末の OPFS にキャッシュする（毎回取りに行かない）。
 */
import { agentGateway, type Voice } from "@/api";
import { DEFAULT_CAPTION } from "./preferences";
import type { SpeakerCondition } from "./tts/pipeline";
import type { VoiceSpec } from "./tts/protocol";

export type SavedVoice = Voice;

/**
 * 話者条件を作ったモデルの系統。話者エンコーダ（v4.1-Small-MF）が変わったら上げる。
 * 一致しない声は話者条件の意味が違うので使わない。
 */
export const SPEAKER_MODEL = "irodori-v4.1-small-mf";
const SPEAKER_DIM = 768;
const CACHE_DIR = "voices";

async function cacheDir(): Promise<FileSystemDirectoryHandle | undefined> {
	try {
		return await (await navigator.storage.getDirectory()).getDirectoryHandle(
			CACHE_DIR,
			{ create: true },
		);
	} catch {
		return undefined;
	}
}

/**
 * キャッシュのファイル名。id だけだと、サーバーの DB を作り直したときなどに別の声の id と重なり、
 * 違う声を読んでしまう。作成日時も含めて、同じ声のときだけ当たるようにする。
 */
const cacheName = (voice: Pick<SavedVoice, "id" | "createdAt">) =>
	`${voice.id}-${voice.createdAt.replace(/[^0-9A-Za-z]/g, "")}.f32`;

async function readCache(
	name: string,
	bytes: number,
): Promise<Float32Array | undefined> {
	try {
		const file = await (
			await (await cacheDir())?.getFileHandle(name)
		)?.getFile();
		return file && file.size === bytes
			? new Float32Array(await file.arrayBuffer())
			: undefined;
	} catch {
		return undefined;
	}
}

async function writeCache(name: string, state: Float32Array) {
	try {
		const handle = await (await cacheDir())?.getFileHandle(name, {
			create: true,
		});
		const writable = await handle?.createWritable();
		await writable?.write(new Blob([state as Float32Array<ArrayBuffer>]));
		await writable?.close();
	} catch {
		// キャッシュできなくても、次からサーバーから取り直すだけ。
	}
}

/** 今のモデルで使える声か。 */
export const usable = (voice: SavedVoice) =>
	voice.speakerModel === SPEAKER_MODEL;

/** 声の話者条件（端末にあればそれを、無ければサーバーから取ってキャッシュする）。 */
async function loadSpeaker(voice: SavedVoice): Promise<SpeakerCondition> {
	const bytes = voice.tokens * SPEAKER_DIM * 4;
	let state = await readCache(cacheName(voice), bytes);
	if (!state) {
		state = new Float32Array(await agentGateway.getAgentVoiceState());
		if (state.byteLength !== bytes)
			throw new Error(`声「${voice.name}」のデータが壊れています`);
		await writeCache(cacheName(voice), state);
	}
	return { state, mask: voice.mask };
}

export type AgentVoice = { voice: SavedVoice; speaker: SpeakerCondition };

/**
 * 選択中エージェントの読み上げの声（管理画面の Bot の「声」で選んだもの）と話者条件。選ばれていない・
 * 今のモデルでは使えない声なら undefined（既定の声で読む）。
 */
export async function loadAgentVoice(): Promise<AgentVoice | undefined> {
	const voice = await agentGateway.getAgentVoice();
	if (!voice || !usable(voice)) return undefined;
	return { voice, speaker: await loadSpeaker(voice) };
}

/**
 * 読み上げに使う声（音声チャット画面とチャットのハンズフリーで共通）。エージェントに声が選ばれていなければ
 * （読み込めなければ）、特徴から作る既定の声にする。
 */
export function agentVoiceSpec(current: AgentVoice | undefined): VoiceSpec {
	// key はサーバーでの生成が話者条件を覚えておくため（同じ声なら毎回送らない）。
	if (current)
		return {
			kind: "clone",
			caption: current.voice.caption,
			state: current.speaker.state,
			mask: current.speaker.mask,
			key: `bot-voice-${current.voice.id}-${current.voice.createdAt}`,
		};
	return { kind: "design", caption: DEFAULT_CAPTION, voiceSeed: 0 };
}
