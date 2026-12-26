/**
 * チャット画面のハンズフリーモードで返事を読み上げる仕組み。音声チャット画面と同じ声・速さの設定を使うが、
 * この端末の音声モデルは読み込まない（重いので）。サーバーで作れればサーバーで、無理ならブラウザ標準の読み上げにする。
 */
import { loadVoicePreferences } from "./preferences";
import { speechSentences } from "./replyText";
import { ServerSpeaker, serverTtsAvailable } from "./serverTts";
import { BrowserSpeaker, ChunkPlayer, type ReplySpeaker } from "./speaker";
import { agentVoiceSpec, loadAgentVoice } from "./voiceStore";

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

	/** 読み上げを止め、AudioContext を閉じる（チャット画面を離れるとき）。閉じた後は使わない。 */
	close() {
		this.stop();
		this.player.close();
	}

	private async choose(): Promise<ReplySpeaker | undefined> {
		const preferences = loadVoicePreferences();
		const browser = BrowserSpeaker.available
			? new BrowserSpeaker(() => 1 / preferences.speed)
			: undefined;
		if (!(await serverTtsAvailable().catch(() => false))) return browser;
		// 選択中エージェント（Bot）の声（音声チャット画面と同じ。読めなければ既定の声にする）。
		const spec = agentVoiceSpec(await loadAgentVoice().catch(() => undefined));
		return new ServerSpeaker(this.player, () => ({
			voice: spec,
			durationScale: preferences.speed,
		}));
	}
}
