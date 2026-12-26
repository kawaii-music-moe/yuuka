export const yen = (value: number) =>
	new Intl.NumberFormat("ja-JP", {
		style: "currency",
		currency: "JPY",
		maximumFractionDigits: 0,
	}).format(value);
export const date = (value: string) =>
	new Intl.DateTimeFormat("ja-JP", {
		month: "numeric",
		day: "numeric",
		weekday: "short",
	}).format(new Date(value));
export const time = (value: string) =>
	new Intl.DateTimeFormat("ja-JP", {
		hour: "2-digit",
		minute: "2-digit",
	}).format(new Date(value));

// `Date#toISOString()` は常に UTC 基準の `YYYY-MM-DD...` を返すため、JST（UTC+9）では
// 00:00〜08:59 の間、日付が 1 日ずれる（例: 9/24 0:00 JST → `2026-09-23T15:00:00.000Z`）。
// カレンダー・家計のように「ブラウザのローカル日付」をキーにしたい箇所は、必ずこちらを使う。
const pad2 = (value: number) => String(value).padStart(2, "0");

/** ローカルタイムゾーン基準の `YYYY-MM-DD` を返す。`toISOString().slice(0, 10)` の代替。 */
export const localDateKey = (value: Date) =>
	`${value.getFullYear()}-${pad2(value.getMonth() + 1)}-${pad2(value.getDate())}`;

/** ローカルタイムゾーン基準の `YYYY-MM` を返す。`toISOString().slice(0, 7)` の代替。 */
export const localMonthKey = (value: Date) => localDateKey(value).slice(0, 7);

/** ローカルタイムゾーン基準の `YYYY-MM-DDTHH:MM` を返す（`datetime-local` の入力欄の値）。 */
export const localDateTimeKey = (value: Date) =>
	`${localDateKey(value)}T${pad2(value.getHours())}:${pad2(value.getMinutes())}`;

/** URL の `?date=YYYY-MM-DD`（チャットのカードから開いたとき）をローカルの日付にする。形が違えば undefined。 */
export function dayFromQuery(value: unknown): Date | undefined {
	if (typeof value !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(value))
		return undefined;
	const [year, month, day] = value.split("-").map(Number);
	const date = new Date(year, month - 1, day);
	return localDateKey(date) === value ? date : undefined;
}

/** 曜日の 1 文字表記（`Date#getDay()` の順）。 */
export const WEEKDAYS = ["日", "月", "火", "水", "木", "金", "土"];

/** 過去の会話の日付の見出し（`2026年12月2日（水）`）。`day` は `YYYY-MM-DD`（ローカル暦日）。 */
export function archiveDayLabel(day: string): string {
	const [year, month, date] = day.split("-").map(Number);
	const weekday = new Intl.DateTimeFormat("ja-JP", { weekday: "short" }).format(
		new Date(year, month - 1, date),
	);
	return `${year}年${month}月${date}日（${weekday}）`;
}

/**
 * 過去の会話で最初に出す日。発言のある日（新しい順）のうち、今日より前の最新の日（今日の分はチャット欄で読める）。
 * 今日しか無ければ今日、何も無ければ undefined。
 */
export const defaultArchiveDay = (days: string[], today: string) =>
	days.find((day) => day < today) ?? days[0];
