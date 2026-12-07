/**
 * チャット入力欄のハンズフリーモード（マイクの長押しで入る）の状態遷移。
 * 聞き取り → 送信 → 返事を待つ → 読み上げ → また聞き取り、を止めるまで繰り返す。
 * 無音・画面を離れた・エラーのときは止める。画面の処理から切り離した純粋なロジック。
 */
export type HandsFreePhase =
	| "idle"
	| "listening"
	| "sending"
	| "speaking"
	| "stopped";

export type HandsFreeEvent =
	| { type: "start" }
	| { type: "heard"; text: string }
	| { type: "replied"; speak: boolean }
	| { type: "spoken" }
	| { type: "stop" }
	| { type: "leave" }
	| { type: "error" };

/** 次の状態。止まっている（idle/stopped）ときは start だけを受け付ける。 */
export function nextHandsFree(
	phase: HandsFreePhase,
	event: HandsFreeEvent,
): HandsFreePhase {
	if (event.type === "stop" || event.type === "leave" || event.type === "error")
		return phase === "idle" ? "idle" : "stopped";
	switch (phase) {
		case "idle":
		case "stopped":
			return event.type === "start" ? "listening" : phase;
		case "listening":
			// 無音のまま聞き取りが終わったら止める。
			if (event.type === "heard")
				return event.text.trim() ? "sending" : "stopped";
			return phase;
		case "sending":
			if (event.type === "replied")
				return event.speak ? "speaking" : "listening";
			return phase;
		case "speaking":
			return event.type === "spoken" ? "listening" : phase;
	}
}

/** モード中（止めるボタンを出す）か。 */
export const handsFreeActive = (phase: HandsFreePhase) =>
	phase !== "idle" && phase !== "stopped";

/** 長押しとみなす時間（ミリ秒）。 */
export const LONG_PRESS_MS = 500;
