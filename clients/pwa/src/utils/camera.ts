// 写真を撮るボタン（`<input type="file" accept="image/*" capture="environment">`）を出すかどうか。

/**
 * 主な操作がタッチの端末（スマホ・タブレット）か。`capture` 付きのファイル選択は、そうした端末ではカメラを開くが、
 * パソコンでは普通のファイル選択と同じになり、「ファイルを選ぶ」ボタンと区別が付かないので、ボタンを出さない。
 */
export function cameraCaptureAvailable(
	win: Pick<Window, "matchMedia"> | undefined = globalThis.window,
): boolean {
	return win?.matchMedia?.("(pointer: coarse)").matches ?? false;
}
