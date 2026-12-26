// デイリータイムラインの表示用の純関数（管理画面から移した表記と同じ）。
import type { TimelinePlanType, TimelineRecordType } from "../api/contracts";
import type { IconName } from "../icons";
import { WEEKDAYS } from "./format";

/** `YYYY-MM-DD` → `12/3(水)`。 */
export function timelineDayLabel(day: string): string {
	const [year, month, date] = day.split("-").map(Number);
	const weekday = WEEKDAYS[new Date(year, month - 1, date).getDay()];
	return `${month}/${date}(${weekday})`;
}

export const PLAN_TYPES: {
	value: TimelinePlanType;
	label: string;
	icon: IconName;
}[] = [
	{ value: "event", label: "イベント", icon: "event" },
	{ value: "task", label: "タスク", icon: "checklist" },
	{ value: "transit", label: "移動", icon: "train" },
	{ value: "free", label: "フリー", icon: "self_improvement" },
];

export const RECORD_TYPES: {
	value: TimelineRecordType;
	label: string;
	icon: IconName;
}[] = [
	{ value: "memo", label: "メモ", icon: "edit_note" },
	{ value: "expense", label: "支出", icon: "payments" },
	{ value: "task_done", label: "完了", icon: "check_circle" },
	{ value: "media", label: "写真・動画", icon: "photo_camera" },
	{ value: "location", label: "場所", icon: "place" },
];

/** 支出の記録の分類（管理画面と同じ）。 */
export const EXPENSE_CATEGORIES = [
	"食費",
	"交通費",
	"日用品",
	"娯楽",
	"医療費",
	"衣服",
	"通信費",
	"光熱費",
	"その他",
];

export const planTypeIcon = (type: string) =>
	PLAN_TYPES.find((item) => item.value === type)?.icon ?? "event";
export const planTypeLabel = (type: string) =>
	PLAN_TYPES.find((item) => item.value === type)?.label ?? type;
export const recordTypeIcon = (type: string) =>
	RECORD_TYPES.find((item) => item.value === type)?.icon ?? "edit_note";
export const recordTypeLabel = (type: string) =>
	RECORD_TYPES.find((item) => item.value === type)?.label ?? type;

/** 計画の時刻（`09:00 〜 10:00` / 片方だけ / 空）。 */
export const planTimeRange = (start: string | null, end: string | null) =>
	[start, end].filter(Boolean).join(" 〜 ");

/** 記録の時刻（`recorded_at` の `HH:MM`）。 */
export const recordTime = (recordedAt: string | null) =>
	recordedAt ? recordedAt.slice(11, 16) : "";

/** 移動の `A → B（路線）`。 */
export function transitText(
	from: string | null,
	to: string | null,
	line: string | null,
): string {
	const route = [from, to].filter(Boolean).join(" → ");
	return line ? `${route}（${line}）` : route;
}
