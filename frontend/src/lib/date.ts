// 画面間で共有する日付の小関数（DOM 非依存）。

/**
 * ブラウザのローカル暦での日付 'YYYY-MM-DD'。
 * toISOString() は UTC の日付になり、日本時間の 9 時前は前日になるので使わない（#233）。
 */
export function localIsoDate(date: Date): string {
	const year = String(date.getFullYear()).padStart(4, "0");
	const month = String(date.getMonth() + 1).padStart(2, "0");
	const day = String(date.getDate()).padStart(2, "0");
	return `${year}-${month}-${day}`;
}

/** ブラウザのローカル暦での今日の日付 'YYYY-MM-DD'。 */
export function todayIso(): string {
	return localIsoDate(new Date());
}
