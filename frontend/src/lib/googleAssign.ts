// Bot が Google アカウントを使うかどうか（チェックボックス）と、API（POST /api/integrated/grants/google）の
// body との変換。Google 連携は 1 人 1 アカウントなので、使うなら primary（＝連携中のアカウント）を指す。
// 「連携サービス」（IntegratedOverlay）と「Bot設定 › 連携の利用許可」（BotAccess）で共有する。
import type { IntegratedBotView } from "./api/types";

export interface GoogleGrantBody {
	botId: string;
	mode: "primary" | "none";
}

/** Bot が Google アカウントを使う設定か（"none" 以外。旧来の特定アカウント指定も「使う」とみなす）。 */
export function googleEnabled(
	bot: Pick<IntegratedBotView, "google_setting">,
): boolean {
	return bot.google_setting !== "none";
}

/** チェックボックスの状態を grantGoogle の body にする。 */
export function googleGrantBody(
	botId: string,
	enabled: boolean,
): GoogleGrantBody {
	return { botId, mode: enabled ? "primary" : "none" };
}
