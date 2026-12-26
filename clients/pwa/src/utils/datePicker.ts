// 見出しに重ねた日付選択（`<input type="date">`）の操作（タイムラインと過去の会話で共通）。

/** デスクトップのブラウザは入力欄の文字部分を押しても日付選択が開かないので、明示的に開く。 */
export function openDatePicker(event: Event) {
	try {
		(event.target as HTMLInputElement).showPicker?.();
	} catch {
		// 開けない環境（古いブラウザ等）は、そのまま入力欄として使う。
	}
}
