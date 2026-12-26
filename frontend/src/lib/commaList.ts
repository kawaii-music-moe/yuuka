/** カンマ区切りの入力（キーワード・タグ）を配列にする。前後の空白と空の要素は取り除く。 */
export function parseCommaList(text: string): string[] {
	return text
		.split(",")
		.map((item) => item.trim())
		.filter((item) => item.length > 0);
}
