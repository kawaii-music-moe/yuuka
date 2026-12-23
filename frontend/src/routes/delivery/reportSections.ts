// 定期報告に載せる内容の並び・表示名と、一覧に出す報告先の文言。
import type { PeriodicReport, ReportSection } from "$lib/api/types";

/** 保存・表示の順。天気・ニュースは各設定欄の見出しに、残りは「そのほかの内容」に置く。 */
export const SECTION_ORDER: ReportSection[] = [
	"weather",
	"news",
	"tasks",
	"schedules",
	"payments",
	"finance",
	"topics",
];

/** 本人だけが見るべき内容。1 つでも選ぶと DM にだけ送る */
export const PRIVATE_SECTIONS: ReportSection[] = [
	"tasks",
	"schedules",
	"payments",
	"finance",
];

export const OTHER_SECTIONS: { value: ReportSection; label: string }[] = [
	{ value: "tasks", label: "タスク（完了・持ち越し）" },
	{ value: "schedules", label: "これからの予定" },
	{ value: "payments", label: "支払い予定" },
	{ value: "finance", label: "家計（収入・支出）" },
	{ value: "topics", label: "会話のトピック" },
];

/** 一覧に出す短い名前 */
const SECTION_SHORT: Record<ReportSection, string> = {
	weather: "天気",
	news: "ニュース",
	tasks: "タスク",
	schedules: "予定",
	payments: "支払い予定",
	finance: "家計",
	topics: "会話トピック",
};

/** 内容ごとの選択状態。picked に含まれるものだけ true にする。 */
export function sectionFlags(
	picked: ReportSection[] = [],
): Record<ReportSection, boolean> {
	return Object.fromEntries(
		SECTION_ORDER.map((s) => [s, picked.includes(s)]),
	) as Record<ReportSection, boolean>;
}

/** 載せる内容を短い名前で並べる（一覧用）。 */
export function describeSections(sections: ReportSection[]): string {
	return sections.map((s) => SECTION_SHORT[s]).join("・");
}

/** 報告先の表示。非公開の内容を含む報告は、設定に関わらず DM に送る。 */
export function describeTarget(
	report: Pick<PeriodicReport, "target_type" | "private">,
): string {
	return report.target_type === "channel" && !report.private
		? "チャンネル"
		: "DM";
}
