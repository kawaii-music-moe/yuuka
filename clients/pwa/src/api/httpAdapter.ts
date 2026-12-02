import type { ReceiptImage } from "../utils/receiptImage";
import { withSelectedAgent } from "./agents";
import { pollForChatReply } from "./chatPolling";
import type {
	AgentSettings,
	ChatActivity,
	ChatAttachment,
	ChatMessage,
	ChatSendAccepted,
	NewCalendarEvent,
	NewVoice,
	SharedNote,
	Todo,
	Transaction,
	Voice,
} from "./contracts";
import type { AgentGateway, ChatWaitOptions } from "./gateway";
import { request, requestBytes, requestEmpty } from "./http";

// `/api/client/*` は選択中エージェント（Bot）のデータを読み書きする（`?botId=`・`agents.ts`）。
const clientRequest = <T>(path: string, init?: RequestInit) =>
	request<T>(withSelectedAgent(path), init);

// 既定は今日（サーバーのローカル暦）の分。`date`（YYYY-MM-DD）でその日の分。
const listChatMessages = (date?: string) =>
	clientRequest<ChatMessage[]>(
		date
			? `/api/client/chat/messages?date=${encodeURIComponent(date)}`
			: "/api/client/chat/messages",
	);
// 応答待ちのポーリング: sinceId より後の発言を日付に関係なく取る（0 時をまたいだ応答も拾う）。
const listChatMessagesAfter = (sinceId: string) => () =>
	clientRequest<ChatMessage[]>(
		`/api/client/chat/messages?sinceId=${encodeURIComponent(sinceId)}`,
	);
const getChatActivity = () =>
	clientRequest<ChatActivity>("/api/client/chat/activity");

// このファイルだけが未確定の HTTP req/res 形式を知る。画面・状態管理層は Gateway のみを利用する。
export const httpAgentGateway: AgentGateway = {
	getHealth: () => clientRequest("/api/client/status"),
	getSettings: () => clientRequest("/api/client/settings"),
	saveSettings: (settings: AgentSettings) =>
		clientRequest("/api/client/settings", {
			method: "PUT",
			body: JSON.stringify(settings),
		}),
	startGoogleAuthorization: async () => {
		const response = await request<{ success: boolean; url: string }>(
			"/api/settings/google/oauth/url",
		);
		return { authorizationUrl: response.url };
	},
	getSharedNote: () => clientRequest("/api/client/shared-note"),
	saveSharedNote: (note: Pick<SharedNote, "title" | "body">) =>
		clientRequest("/api/client/shared-note", {
			method: "PUT",
			body: JSON.stringify(note),
		}),
	listTodos: () => clientRequest("/api/client/todos"),
	createTodo: (todo: Pick<Todo, "title" | "dueDate" | "list">) =>
		clientRequest("/api/client/todos", {
			method: "POST",
			body: JSON.stringify(todo),
		}),
	updateTodo: (id: string, patch: Pick<Todo, "completed">) =>
		clientRequest(`/api/client/todos/${id}`, {
			method: "PATCH",
			body: JSON.stringify(patch),
		}),
	listCalendarEvents: (from: string, to: string) =>
		clientRequest(`/api/client/calendar/events?from=${from}&to=${to}`),
	createCalendarEvent: (event: NewCalendarEvent) =>
		clientRequest("/api/client/calendar/events", {
			method: "POST",
			body: JSON.stringify(event),
		}),
	getFinanceSummary: (month: string) =>
		clientRequest(`/api/client/finance/summary?month=${month}`),
	listTransactions: (month: string) =>
		clientRequest(`/api/client/finance/transactions?month=${month}`),
	createTransaction: (transaction: Omit<Transaction, "id">) =>
		clientRequest("/api/client/finance/transactions", {
			method: "POST",
			body: JSON.stringify(transaction),
		}),
	scanReceipt: (image: ReceiptImage) =>
		clientRequest("/api/client/finance/receipt", {
			method: "POST",
			body: JSON.stringify(image),
		}),
	listChatMessages,
	listChatDays: () => clientRequest<string[]>("/api/client/chat/days"),
	// 202 Accepted（応答はバックグラウンド生成）→ 履歴を sinceId 起点でポーリングして完了を検知する。
	sendChatMessage: async (
		content: string,
		attachments: ChatAttachment[],
		options?: ChatWaitOptions,
	) => {
		const accepted = await clientRequest<ChatSendAccepted>(
			"/api/client/chat/messages",
			{
				method: "POST",
				body: JSON.stringify({ content, attachments }),
				signal: options?.signal,
			},
		);
		return pollForChatReply({
			listMessages: listChatMessagesAfter(accepted.sinceId),
			getActivity: getChatActivity,
			sinceId: accepted.sinceId,
			...options,
		});
	},
	waitForChatReply: (sinceId: string, options?: ChatWaitOptions) =>
		pollForChatReply({
			listMessages: listChatMessagesAfter(sinceId),
			getActivity: getChatActivity,
			sinceId,
			...options,
		}),
	// 声はユーザー本人のもの（`?botId=` を付けない）。
	listVoices: () => request<Voice[]>("/api/client/voices"),
	getVoiceState: (id: string) =>
		requestBytes(`/api/client/voices/${encodeURIComponent(id)}/state`),
	createVoice: (voice: NewVoice) =>
		request<Voice>("/api/client/voices", {
			method: "POST",
			body: JSON.stringify(voice),
		}),
	updateVoice: (id: string, patch: Partial<Pick<Voice, "name" | "caption">>) =>
		request<Voice>(`/api/client/voices/${encodeURIComponent(id)}`, {
			method: "PATCH",
			body: JSON.stringify(patch),
		}),
	deleteVoice: (id: string) =>
		requestEmpty(`/api/client/voices/${encodeURIComponent(id)}`, {
			method: "DELETE",
		}),
};
