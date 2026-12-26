// OAuth などの認可から戻ってきたときに付いてくる結果クエリ（?oauth=… 等）の後片付け。

/**
 * params から keys を消した URL へ、履歴を増やさずにアドレスバーを置き換える。
 * 結果をトーストで知らせた後、再読み込みで同じ通知が出ないようにするために使う。
 */
export function replaceQueryWithout(
	params: URLSearchParams,
	keys: readonly string[],
): void {
	for (const key of keys) params.delete(key);
	const query = params.toString();
	window.history.replaceState(
		window.history.state,
		"",
		`${window.location.pathname}${query ? `?${query}` : ""}`,
	);
}
