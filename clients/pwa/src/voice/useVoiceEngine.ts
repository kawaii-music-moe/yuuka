import { computed, onScopeDispose, type Ref, ref } from "vue";
import { type EngineStatus, usesIrodori } from "./engineStatus";
import { ServerSpeaker, serverTtsAvailable } from "./serverTts";
import {
	BrowserSpeaker,
	ChunkPlayer,
	IrodoriSpeaker,
	type ReplySpeaker,
} from "./speaker";
import { irodoriClient } from "./tts/client";
import type { VoiceSpec } from "./tts/protocol";

export type VoiceEngineOptions = {
	/** 今読み上げに使う声。 */
	voice: () => VoiceSpec;
	/** 話す速さ（duration_scale。大きいほどゆっくり）。 */
	speed: Ref<number>;
	/** この端末で作れても、サーバーで作る。 */
	useServer: Ref<boolean>;
};

/**
 * 返答を読み上げる仕組みを選ぶ。この端末で Irodori-TTS を動かせればこの端末で、無理ならサーバーで、
 * それも無ければブラウザ標準の読み上げを使う。
 */
export function useVoiceEngine(options: VoiceEngineOptions) {
	const status = ref<EngineStatus>({ kind: "checking" });
	/** サーバーでの音声生成が使えるか（設定されていて、動いているか）。 */
	const serverAvailable = ref(false);
	const canUseIrodori = computed(() => usesIrodori(status.value));

	const client = irodoriClient();
	const player = new ChunkPlayer();
	const synthesis = () => ({
		voice: options.voice(),
		durationScale: options.speed.value,
	});
	const onDevice = new IrodoriSpeaker(client, player, synthesis);
	const onServer = new ServerSpeaker(player, synthesis);
	const browser = BrowserSpeaker.available
		? new BrowserSpeaker(() => 1 / options.speed.value)
		: undefined;
	let disposed = false;
	onScopeDispose(() => {
		disposed = true;
		// 画面ごとに作る AudioContext を閉じる（開いたままだと画面を開くたびに増える・#331）。
		player.close();
	});

	/** 今読み上げに使う仕組み（どれも使えなければ undefined）。 */
	function speaker(): ReplySpeaker | undefined {
		if (status.value.kind === "ready") return onDevice;
		// この端末のモデルを準備している間も、サーバーが使えればそちらで読む。
		if (status.value.kind === "server" || serverAvailable.value)
			return onServer;
		return browser;
	}

	/** この端末で作れないときの行き先（サーバーが使えればサーバー、無ければ標準の読み上げ）。 */
	function fallBack(reason: string, retry = false) {
		if (serverAvailable.value) status.value = { kind: "server", reason };
		else
			status.value = browser
				? { kind: "browser", reason, retry }
				: { kind: "none", reason };
	}

	/** この端末で作るときは、今の声の準備を先に始めておく（最初の読み上げを速くする）。 */
	function warmUp() {
		if (status.value.kind === "ready")
			void client.prepareVoice(options.voice()).catch(() => undefined);
	}

	/** この端末に音声モデルを（無ければダウンロードして）読み込む。 */
	async function prepareModel() {
		status.value = {
			kind: "loading",
			loaded: 0,
			total:
				status.value.kind === "needs-download" ? status.value.totalBytes : 1,
		};
		try {
			const adapter = await client.load((loaded, total) => {
				status.value = { kind: "loading", loaded, total };
			});
			if (disposed) return;
			status.value = { kind: "ready", adapter };
			warmUp();
		} catch (cause) {
			const reason = cause instanceof Error ? cause.message : String(cause);
			fallBack(`この端末で音声モデルを読み込めませんでした: ${reason}`, true);
		}
	}

	/** どこで声を作るかを決める（画面を開いたとき・設定を変えたとき・モデルを消したとき）。 */
	async function check() {
		const [probe, server] = await Promise.all([
			client.probe(),
			serverTtsAvailable(),
		]);
		serverAvailable.value = server;
		if (options.useServer.value && server) {
			status.value = {
				kind: "server",
				reason: "設定で、サーバーで作るようにしています",
			};
			return;
		}
		if (!probe.supported) {
			fallBack(probe.reason ?? "この端末では声を作れません");
			return;
		}
		if (probe.stored) await prepareModel();
		else
			status.value = { kind: "needs-download", totalBytes: probe.totalBytes };
	}

	/** この端末に保存した音声モデルを消し、どこで声を作るかを決め直す。 */
	async function clearStoredModel() {
		await client.clearStored();
		await check();
	}

	/** ユーザー操作の中で音を鳴らせる状態にしておく（自動再生の制限）。 */
	const unlockAudio = () => player.unlock().catch(() => undefined);

	return {
		status,
		serverAvailable,
		canUseIrodori,
		speaker,
		warmUp,
		prepareModel,
		check,
		clearStoredModel,
		unlockAudio,
	};
}
