// Discord タブの各セクション（ギルド・チャンネル・メンバー・ロール）が共通で使う小関数。
import { pushToast, toastError } from "$lib/stores/toast";
import type { AssistantGuild } from "../config/configTypes";

/** ギルドが一つも無いときに、ギルド単位の操作をしようとした場合の案内。 */
export const NO_GUILD_MESSAGE = "先に応答許可ギルドを追加してください。";

/** Discord の ID（数字だけの snowflake）として受け付ける形か。 */
export function isDiscordId(value: string): boolean {
	return /^\d{5,25}$/.test(value);
}

/**
 * ギルド一覧が変わったときの選択の補正。一覧が空なら未選択、今の選択が一覧に無ければ先頭を選ぶ。
 * 選択が一覧にあればそのまま返す。
 */
export function ensureGuildSelected(
	guilds: AssistantGuild[],
	selected: string,
): string {
	if (guilds.length === 0) return "";
	return guilds.some((g) => g.guild_id === selected)
		? selected
		: guilds[0].guild_id;
}

/**
 * 応答許可リスト類の追加・削除を送る。成功したら onSuccess を呼び、success:false や
 * 通信エラーはエラートーストで知らせる。
 */
export async function submitListChange(
	request: () => Promise<{ success?: boolean; message?: string }>,
	onSuccess: () => void,
): Promise<void> {
	try {
		const res = await request();
		if (res.success) onSuccess();
		else pushToast(res.message ?? "操作に失敗しました。", "error");
	} catch (err) {
		toastError(err, "通信エラーが発生しました。");
	}
}
