// 主な操作がタッチの端末（スマホ・タブレット）かどうか。パソコン向けとスマホ向けで操作を変えるところで使う。
// - 写真を撮るボタン（`capture` 付きのファイル選択）: パソコンでは普通のファイル選択と同じになり、
//   「ファイルを選ぶ」ボタンと区別が付かないので出さない。
// - チャットの入力欄の Enter: 画面上のキーボードでは改行にし、送信はボタンで行う（Android と同じ）。

/** 主な操作がタッチの端末か（`(pointer: coarse)`）。ブラウザの外では false。 */
export function isTouchPrimary(
	win: Pick<Window, "matchMedia"> | undefined = globalThis.window,
): boolean {
	return win?.matchMedia?.("(pointer: coarse)").matches ?? false;
}
