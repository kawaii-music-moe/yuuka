export type HealthStatus = {
	status: "ok" | "error";
	service: string;
	checkedAt: string;
};
export type AgentSettings = {
	googleConnected: boolean;
	googleAccount?: string;
	model: string;
	persona: string;
};
export type SharedNote = {
	id: string;
	title: string;
	body: string;
	updatedAt: string;
};
export type Todo = {
	id: string;
	title: string;
	dueDate?: string;
	completed: boolean;
	list: string;
};
/** 予定の追加。日時はローカル暦の `YYYY-MM-DDTHH:MM`（`datetime-local` の値）。 */
export type NewCalendarEvent = {
	title: string;
	startsAt: string;
	endsAt?: string;
	description?: string;
};
export type CalendarEvent = {
	id: string;
	title: string;
	startsAt: string;
	endsAt: string;
	calendar: string;
	calendarName?: string;
	color: string;
};
export type Transaction = {
	id: string;
	date: string;
	category: string;
	description: string;
	amount: number;
	kind: "income" | "expense";
};
/** レシートから読み取った取引の下書き。読み取れなかった欄は null。 */
export type ReceiptDraft = {
	date: string | null;
	kind: "income" | "expense";
	category: string;
	description: string;
	amount: number | null;
};
export type FinanceSummary = {
	income: number;
	expense: number;
	balance: number;
	month: string;
};
export type ChatReference = {
	type: "todo" | "calendar" | "finance" | "note";
	id?: string;
	title: string;
	description: string;
	href: string;
	/** 何をした記録か（「予定を登録」等）。画面を開くだけのカードには無い。 */
	meta?: string;
	/** 記録の日付（YYYY-MM-DD）。開いた画面をその日に合わせる。 */
	date?: string;
};
/** 返信先の発言の引用（`content` は先頭だけ）。 */
export type ChatReplyTo = {
	id: string;
	role: "user" | "agent";
	content: string;
};
/** リッチ返信の埋め込みフィールド（Discord Embed 相当）。 */
export type ChatEmbedField = { name: string; value: string; inline: boolean };
/**
 * リッチ返信の埋め込み（`GET /api/client/chat/messages` の `embeds`）。
 * `color` は 0xRRGGBB の数値。すべて省略可能（サーバーは値が無い項目を送らない）。
 */
export type ChatEmbed = {
	title?: string;
	description?: string;
	color?: number;
	fields?: ChatEmbedField[];
	footer?: string;
};
/**
 * リッチ返信のファイル添付（`files`）。実体は認証必須・所有者スコープの `url`
 * （`GET /api/client/chat/attachments/:id`）から取得する。
 */
export type ChatFile = {
	id: string;
	name: string;
	mimeType: string;
	url: string;
};
/** チャット送信の添付（base64）。 */
export type ChatAttachment = {
	name: string;
	mimeType: string;
	dataBase64: string;
};
export type ChatMessage = {
	id: string;
	role: "user" | "agent";
	content: string;
	createdAt: string;
	references?: ChatReference[];
	embeds?: ChatEmbed[];
	files?: ChatFile[];
	/** リマインド・予定などの「お知らせ」をチャットにも残したもの（返信ではないので、応答待ちの完了とみなさない）。 */
	notification?: boolean;
	/** 返信先（返信でない・返信先がもう無いときは省略）。 */
	replyTo?: ChatReplyTo;
};
/**
 * `POST /api/client/chat/messages` の `202 Accepted` 応答。応答はバックグラウンドで生成される。
 * `sinceId` より大きい `id` を持つ `role:'agent'` のメッセージが `GET /api/client/chat/messages`
 * に現れたら完了（失敗・タイムアウト時もサーバーが終端のエラー応答を保存するため必ず現れる）。
 */
export type ChatSendAccepted = {
	status: "pending";
	sinceId: string;
	/** 保存した自分の発言の id。 */
	messageId?: string;
};
/**
 * 応答待ちの進行状況（`GET /api/client/chat/activity`）。進行中のターンが無ければ `idle`。
 * `tool` はツール実行中（`state: 'tool'`）だけ付くツール名。
 */
export type ChatActivity = {
	state: "idle" | "thinking" | "writing" | "tool";
	tool?: string;
};
/**
 * 読み上げの声（`GET /api/client/voice?botId=`・Irodori-TTS の話者条件）。Bot ごとに管理画面の「声」で作って選び、
 * その Bot と話す人全員が同じ声を聞く。話者条件の本体（f32 の tokens × 768）は `GET /api/client/voice/state?botId=`。
 */
export type Voice = {
	id: string;
	name: string;
	/** 話し方の指定（キャプション）。空なら指定なし。 */
	caption: string;
	/** `sample` は声のサンプルから、`design` はキャプションと声の番号から作った声。 */
	source: "sample" | "design";
	/** 元にした音声の長さ（秒）。 */
	seconds: number;
	/** 話者条件を作ったモデルの系統。今のモデルと違えば使えない。 */
	speakerModel: string;
	tokens: number;
	mask: boolean[];
	/** その Bot の読み上げに使う声か（PWA が受け取るのは常に選択中の声）。 */
	active: boolean;
	createdAt: string;
	updatedAt: string;
};
/** デイリータイムラインの計画の種類。 */
export type TimelinePlanType = "event" | "task" | "transit" | "free";
/** デイリータイムラインの記録の種類（`media` は写真・動画のアップロードで作る）。 */
export type TimelineRecordType =
	| "memo"
	| "expense"
	| "task_done"
	| "media"
	| "location";
/**
 * デイリータイムラインの計画（`GET /api/timeline/day` の `blocks`）。管理画面と共通の API なので、
 * 項目名はサーバーの形（snake_case・数値 id）のまま。
 */
export type TimelinePlanBlock = {
	id: number;
	date: string;
	start_time: string | null;
	end_time: string | null;
	type: string;
	title: string;
	description: string | null;
	transit_from: string | null;
	transit_to: string | null;
	transit_line: string | null;
};
/** デイリータイムラインの記録（`records`）。`media_path` は `GET /api/timeline/media/:filename` のファイル名。 */
export type TimelineRecord = {
	id: number;
	date: string;
	recorded_at: string;
	type: string;
	title: string | null;
	content: string | null;
	amount: number | null;
	expense_category: string | null;
	media_path: string | null;
	media_type: string | null;
	location: string | null;
};
export type TimelineDay = {
	blocks: TimelinePlanBlock[];
	records: TimelineRecord[];
};
/** 前後で計画か記録のある最寄りの日（無い方向は null）。 */
export type TimelineNeighbors = { prev: string | null; next: string | null };
/** 計画の追加・編集。時刻は `HH:MM`。 */
export type TimelinePlanInput = {
	date: string;
	type: TimelinePlanType;
	title: string;
	startTime?: string;
	endTime?: string;
	description?: string;
	transitFrom?: string;
	transitTo?: string;
	transitLine?: string;
};
/** 記録の追加（写真・動画は `TimelineMediaInput`）。 */
export type TimelineRecordInput = {
	date: string;
	type: Exclude<TimelineRecordType, "media">;
	title?: string;
	content?: string;
	location?: string;
	amount?: number;
	category?: string;
};
/** 写真・動画の記録。`base64` はデータ URI の頭を除いた本体。 */
export type TimelineMediaInput = {
	date: string;
	base64: string;
	mimeType: string;
	title?: string;
	location?: string;
};
