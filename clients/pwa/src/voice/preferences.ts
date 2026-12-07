// 音声画面の設定。この端末（ブラウザ）だけに保存する（読み上げの声は Bot ごとにサーバー・voiceStore.ts）。
import { readStorage, writeStorage } from "../utils/storage";

/** Bot に声が選ばれていないときに読む、特徴（キャプション）から作る既定の声。 */
export const DEFAULT_CAPTION = "落ち着いた、近い距離感の若い女性話者";
/** 話す速さ（上流の duration_scale。大きいほどゆっくり）。 */
export const SPEEDS = [
	{ value: 0.85, label: "速い" },
	{ value: 0.93, label: "やや速い" },
	{ value: 1, label: "ふつう" },
	{ value: 1.1, label: "ややゆっくり" },
	{ value: 1.2, label: "ゆっくり" },
];

export type VoicePreferences = {
	/** 読み終えたら次の発話を聞き始める。 */
	handsFree: boolean;
	speed: number;
	/** この端末の GPU を使わず、サーバーで作る（GPU が弱い・電池を減らしたくない端末向け）。 */
	useServer: boolean;
};

const KEYS: Record<keyof VoicePreferences, string> = {
	handsFree: "agent-desk:voice-hands-free",
	speed: "agent-desk:voice-speed",
	useServer: "agent-desk:voice-use-server",
};

/** 保存した設定（無い・壊れている項目は既定値）。 */
export function loadVoicePreferences(): VoicePreferences {
	return {
		handsFree: readStorage(KEYS.handsFree) === "1",
		speed: Number(readStorage(KEYS.speed) ?? 1) || 1,
		useServer: readStorage(KEYS.useServer) === "1",
	};
}

export function saveVoicePreference<K extends keyof VoicePreferences>(
	key: K,
	value: VoicePreferences[K],
): void {
	writeStorage(
		KEYS[key],
		typeof value === "boolean" ? (value ? "1" : "0") : String(value),
	);
}
