import type { ReceiptImage } from "../utils/receiptImage";
import type { ChatPollOptions } from "./chatPolling";
import type {
	AgentSettings,
	CalendarEvent,
	ChatAttachment,
	ChatMessage,
	FinanceSummary,
	HealthStatus,
	NewCalendarEvent,
	NewVoice,
	ReceiptDraft,
	SharedNote,
	Todo,
	Transaction,
	Voice,
} from "./contracts";

/** 応答待ちの間に受け取れるもの（経過時間・進行状況）と中断。 */
export type ChatWaitOptions = Pick<
	ChatPollOptions,
	"onTick" | "onActivity" | "signal"
>;

/** UI が依存する唯一の API 契約。バックエンド仕様変更時は adapter だけを変更する。 */
export interface AgentGateway {
	getHealth(): Promise<HealthStatus>;
	getSettings(): Promise<AgentSettings>;
	saveSettings(settings: AgentSettings): Promise<AgentSettings>;
	startGoogleAuthorization(): Promise<{ authorizationUrl: string }>;
	getSharedNote(): Promise<SharedNote>;
	saveSharedNote(note: Pick<SharedNote, "title" | "body">): Promise<SharedNote>;
	listTodos(): Promise<Todo[]>;
	createTodo(todo: Pick<Todo, "title" | "dueDate" | "list">): Promise<Todo>;
	updateTodo(id: string, patch: Pick<Todo, "completed">): Promise<Todo>;
	listCalendarEvents(from: string, to: string): Promise<CalendarEvent[]>;
	createCalendarEvent(event: NewCalendarEvent): Promise<CalendarEvent>;
	getFinanceSummary(month: string): Promise<FinanceSummary>;
	listTransactions(month: string): Promise<Transaction[]>;
	createTransaction(transaction: Omit<Transaction, "id">): Promise<Transaction>;
	/**
	 * レシート画像を読み取り、取引の下書きを返す（登録はしない。フォームで確認してから createTransaction する）。
	 * 形式不正・キー未設定（400）・読み取れない（422）・レート制限（429）等は `ApiError`（`serverMessage` に案内文）で失敗する。
	 */
	scanReceipt(image: ReceiptImage): Promise<ReceiptDraft>;
	/**
	 * チャットの発言を古い順に返す。`date`（YYYY-MM-DD・ローカル暦日）を省くとサーバーの今日の分
	 * （チャット欄は毎日 0 時に空になる）。過去の会話の閲覧では日付を指定する。
	 */
	listChatMessages(date?: string): Promise<ChatMessage[]>;
	/** チャットの発言がある日（YYYY-MM-DD）を新しい順に返す（過去の会話の日付選択用）。 */
	listChatDays(): Promise<string[]>;
	/**
	 * メッセージ（本文と添付）を送り、エージェントの応答が届くまで待って返す。本文が空でも添付があれば送れる。サーバーは重いターンを非同期実行する
	 * （`202` + 履歴のポーリング）ため、この呼び出しは数十秒〜数分かかりうる。`onTick` で待機中の
	 * 経過を、`signal` で中断を受け取れる。同期的に拒否された場合（空・キー未設定 400 / 処理中 409 /
	 * レート制限 429）は `ApiError`（`serverMessage` に案内文）で即座に失敗する。待ちきれなければ
	 * `ChatReplyTimeoutError`。
	 */
	sendChatMessage(
		content: string,
		attachments: ChatAttachment[],
		options?: ChatWaitOptions,
	): Promise<ChatMessage>;
	/** 送信済みだが応答待ちのターン（リロード後など）の応答を待つ。`sinceId` は最後に見えた id。 */
	waitForChatReply(
		sinceId: string,
		options?: ChatWaitOptions,
	): Promise<ChatMessage>;
	/** 音声チャットの声（ユーザー本人のもの・エージェントに依らない）。 */
	listVoices(): Promise<Voice[]>;
	/** 声の話者条件の本体（f32 リトルエンディアン）。 */
	getVoiceState(id: string): Promise<ArrayBuffer>;
	/** 声を保存する。保存数の上限（409）・`users` 行が無い（404）などは `ApiError`。 */
	createVoice(voice: NewVoice): Promise<Voice>;
	updateVoice(
		id: string,
		patch: Partial<Pick<Voice, "name" | "caption">>,
	): Promise<Voice>;
	deleteVoice(id: string): Promise<void>;
}
