/**
 * チャット画面のハンズフリーモードで返事を読み上げる仕組み。音声チャット画面と同じ声・速さの設定を使うが、
 * この端末の音声モデルは読み込まない（重いので）。サーバーで作れればサーバーで、無理ならブラウザ標準の読み上げにする。
 */
import { DEFAULT_CAPTION, loadVoicePreferences } from "./preferences";
import { speechSentences } from "./replyText";
import { ServerSpeaker, serverTtsAvailable } from "./serverTts";
import { BrowserSpeaker, ChunkPlayer, type ReplySpeaker } from "./speaker";
import type { VoiceSpec } from "./tts/protocol";
import { listVoices, loadSpeaker, usable } from "./voiceStore";

export class ChatReplySpeaker {
	private readonly player = new ChunkPlayer();
	private current?: ReplySpeaker;
	private chosen?: Promise<ReplySpeaker | undefined>;

	/** ユーザー操作の中で呼ぶ（自動再生の制限）。読み上げの仕組みの準備もここで始めておく。 */
	async unlock() {
		await this.player.unlock().catch(() => undefined);
		this.chosen ??= this.choose();
	}

	/** 返事を読み上げ、読み終える（または止められる）と解決する。読み上げられなければ何もしない。 */
	async speak(text: string): Promise<void> {
		this.chosen ??= this.choose();
		this.current = await this.chosen;
		await this.current?.speak(speechSentences(text));
	}

	stop() {
		this.current?.stop();
	}

	private async choose(): Promise<ReplySpeaker | undefined> {
		const preferences = loadVoicePreferences();
		const browser = BrowserSpeaker.available
			? new BrowserSpeaker(() => 1 / preferences.speed)
			: undefined;
		if (!(await serverTtsAvailable().catch(() => false))) return browser;
		const voice = await this.voiceSpec(preferences).catch(() => undefined);
		const spec: VoiceSpec = voice ?? {
			kind: "design",
			caption: preferences.caption.trim() || DEFAULT_CAPTION,
			voiceSeed: preferences.voiceSeed,
		};
		return new ServerSpeaker(this.player, () => ({
			voice: spec,
			durationScale: preferences.speed,
		}));
	}

	/** 音声チャット画面で選んでいる保存した声（読めなければ undefined で、特徴から作る声にする）。 */
	private async voiceSpec(
		preferences: ReturnType<typeof loadVoicePreferences>,
	): Promise<VoiceSpec | undefined> {
		const saved = (await listVoices()).find(
			(voice) => voice.id === preferences.selectedVoice,
		);
		if (!saved || !usable(saved)) return undefined;
		const condition = await loadSpeaker(saved);
		return {
			kind: "clone",
			caption: saved.caption,
			state: condition.state,
			mask: condition.mask,
			key: `${saved.id}-${saved.createdAt}`,
		};
	}
}
