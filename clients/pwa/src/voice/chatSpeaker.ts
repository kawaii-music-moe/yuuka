/**
 * チャット画面のハンズフリーモードで返事を読み上げる仕組み。音声チャット画面と同じ声・速さの設定を使うが、
 * この端末の音声モデルは読み込まない（重いので）。サーバーで作れればサーバーで、無理ならブラウザ標準の読み上げにする。
 */
import { DEFAULT_CAPTION, loadVoicePreferences } from "./preferences";
import { speechSentences } from "./replyText";
import { ServerSpeaker, serverTtsAvailable } from "./serverTts";
import { BrowserSpeaker, ChunkPlayer, type ReplySpeaker } from "./speaker";
import type { VoiceSpec } from "./tts/protocol";
import { loadAgentVoice } from "./voiceStore";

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
		const voice = await this.voiceSpec().catch(() => undefined);
		const spec: VoiceSpec = voice ?? {
			kind: "design",
			caption: DEFAULT_CAPTION,
			voiceSeed: 0,
		};
		return new ServerSpeaker(this.player, () => ({
			voice: spec,
			durationScale: preferences.speed,
		}));
	}

	/** 選択中エージェント（Bot）の声（音声チャット画面と同じ。読めなければ undefined で、既定の声にする）。 */
	private async voiceSpec(): Promise<VoiceSpec | undefined> {
		const current = await loadAgentVoice();
		if (!current) return undefined;
		return {
			kind: "clone",
			caption: current.voice.caption,
			state: current.speaker.state,
			mask: current.speaker.mask,
			key: `bot-voice-${current.voice.id}-${current.voice.createdAt}`,
		};
	}
}
