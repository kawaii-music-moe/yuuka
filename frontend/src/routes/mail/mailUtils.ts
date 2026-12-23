// メールタブの表示用の純関数（DOM 非依存）。
import type {
	MailCondition,
	MailRuleField,
	MailRuleOp,
	MailSettingsView,
	MailStatus,
	MailSyncView,
} from "$lib/api/types";

export const STATUS_LABELS: Record<MailStatus, string> = {
	new: "取得待ち",
	pending: "要約待ち",
	done: "要約済み",
	skipped: "除外",
	review: "要確認",
};

const CATEGORY_LABELS: Record<string, string> = {
	payment: "請求・支払い",
	transaction: "決済・領収",
	schedule: "日程",
	task_request: "依頼",
	security: "セキュリティ",
	newsletter: "お知らせ・メルマガ",
	other: "その他",
};

export function categoryLabel(category: string | null): string {
	return category ? (CATEGORY_LABELS[category] ?? "その他") : "";
}

export const FIELD_OPTIONS: { value: MailRuleField; label: string }[] = [
	{ value: "from", label: "差出人" },
	{ value: "to", label: "宛先" },
	{ value: "subject", label: "件名" },
	{ value: "list_id", label: "メーリングリスト" },
];

const OP_LABELS: Record<MailRuleOp, string> = {
	domain: "のドメインが",
	contains: "に次を含む",
	equals: "が次と同じ",
};

/** その項目で選べる比べ方（ドメインはアドレスの項目だけ）。 */
export function opOptions(
	field: MailRuleField,
): { value: MailRuleOp; label: string }[] {
	const ops: MailRuleOp[] =
		field === "from" || field === "to"
			? ["domain", "contains", "equals"]
			: ["contains", "equals"];
	return ops.map((value) => ({ value, label: OP_LABELS[value] }));
}

/** 条件を一覧に出す文にする。 */
export function describeCondition(c: MailCondition): string {
	const field = FIELD_OPTIONS.find((f) => f.value === c.field)?.label ?? "";
	return `${field}${OP_LABELS[c.op]}「${c.value}」`;
}

/** 通知 1 件の種類と結果。 */
export function deliveryLabel(kind: string, status: string): string {
	const kinds: Record<string, string> = {
		digest: "まとめ",
		urgent: "急ぎ",
		reauth: "再連携のお願い",
	};
	const statuses: Record<string, string> = {
		pending: "送信待ち",
		sending: "送信中",
		sent: "送信済み",
		failed: "送信できませんでした",
		unknown: "届いたか不明",
	};
	return `${kinds[kind] ?? kind}: ${statuses[status] ?? status}`;
}

export interface MailNotice {
	tone: "ok" | "warn";
	text: string;
	/** Google の連携をやり直すボタンを出すか */
	relink: boolean;
}

/** 有効にしたあとの同期の状態を 1 文にする。 */
export function syncNotice(sync: MailSyncView | null): MailNotice {
	if (!sync?.lastSyncedAt && (!sync || sync.status === "active")) {
		return {
			tone: "ok",
			text: "まもなく最初の確認を始めます。これから届くメールが対象です。",
			relink: false,
		};
	}
	switch (sync?.status) {
		case "needs_reauth":
			return {
				tone: "warn",
				text: "Google の連携が切れたため、メールを確認できません。連携し直すと、止まっていた間のメールから続けます。",
				relink: true,
			};
		case "not_granted":
			return {
				tone: "warn",
				text: "Gmail の読み取りが許可されていないため、メールを確認できません。",
				relink: true,
			};
		case "error":
			return {
				tone: "warn",
				text: "Gmail の確認に続けて失敗しています。間隔を空けて自動で試し直します。",
				relink: false,
			};
		default:
			return {
				tone: "ok",
				text: `最後の確認: ${sync?.lastSyncedAt ?? "-"}`,
				relink: false,
			};
	}
}

/** 有効にする前に足りないもの（そろっていれば null）。 */
export function setupBlocker(
	view: Pick<MailSettingsView, "account">,
): "account" | "gmail" | null {
	if (!view.account) return "account";
	return view.account.gmailGranted ? null : "gmail";
}
