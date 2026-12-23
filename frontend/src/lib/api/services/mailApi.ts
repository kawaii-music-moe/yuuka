// mailApi — メールの要約（/api/mail/*）。bot-scoped（scope:'bot'）。
import { api } from "../client";
import type {
	ApiResponse,
	MailDetailResponse,
	MailListResponse,
	MailRuleInput,
	MailRulePreviewResponse,
	MailRulesResponse,
	MailSettingsInput,
	MailSettingsResponse,
	MailStatus,
} from "../types";

const BOT = { scope: "bot" } as const;

export const mailApi = {
	/** GET /api/mail/settings — 設定・連携と同期の状態・件数 */
	settings: () => api.get<MailSettingsResponse>("/api/mail/settings", BOT),
	/** POST /api/mail/settings — 変えるキーだけ送る。有効にするときは consent が要る */
	saveSettings: (body: MailSettingsInput) =>
		api.post<ApiResponse>("/api/mail/settings", body, BOT),
	/** GET /api/mail/rules — 当てる順 */
	rules: () => api.get<MailRulesResponse>("/api/mail/rules", BOT),
	/** POST /api/mail/rules/save — id があれば更新 */
	saveRule: (id: number | null, rule: MailRuleInput) =>
		api.post<ApiResponse>("/api/mail/rules/save", { id, rule }, BOT),
	/** POST /api/mail/rules/delete */
	deleteRule: (id: number) =>
		api.post<ApiResponse>("/api/mail/rules/delete", { id }, BOT),
	/** POST /api/mail/rules/preview — 保存済みのメールに当てた結果（何も変えない） */
	previewRule: (rule: MailRuleInput) =>
		api.post<MailRulePreviewResponse>("/api/mail/rules/preview", { rule }, BOT),
	/** GET /api/mail/messages — 新しい順。before より古いものを返す */
	messages: (query: { status?: MailStatus; before?: number }) =>
		api.get<MailListResponse>("/api/mail/messages", { ...BOT, query }),
	/** GET /api/mail/messages/{id} — 本文と要約の詳細 */
	message: (id: number) =>
		api.get<MailDetailResponse>(`/api/mail/messages/${id}`, BOT),
	/** POST /api/mail/messages/reprocess — 除外の解除・要確認のやり直し */
	reprocess: (id: number) =>
		api.post<ApiResponse>("/api/mail/messages/reprocess", { id }, BOT),
	/** POST /api/mail/messages/delete-all — 保存したメールをすべて消す */
	deleteAll: () =>
		api.post<ApiResponse>("/api/mail/messages/delete-all", {}, BOT),
};
