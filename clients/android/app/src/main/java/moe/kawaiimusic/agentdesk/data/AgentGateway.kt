package moe.kawaiimusic.agentdesk.data

import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import java.net.URLEncoder

/** UI が依存する唯一の API 契約（clients/pwa/src/api/gateway.ts と同じ）。バックエンド変更時は adapter だけを変更する。 */
interface AgentGateway {
    suspend fun getCurrentUser(): SessionUser?
    suspend fun getHealth(): HealthStatus
    suspend fun getSettings(): AgentSettings
    suspend fun saveSettings(settings: AgentSettings): AgentSettings
    suspend fun startGoogleAuthorization(): String
    suspend fun getSharedNote(): SharedNote
    suspend fun saveSharedNote(note: SharedNoteInput): SharedNote
    suspend fun listTodos(): List<Todo>
    suspend fun createTodo(todo: TodoInput): Todo
    suspend fun updateTodo(id: String, patch: TodoPatch): Todo
    suspend fun listCalendarEvents(from: String, to: String): List<CalendarEvent>
    suspend fun createCalendarEvent(event: NewCalendarEvent): CalendarEvent
    suspend fun getFinanceSummary(month: String): FinanceSummary
    suspend fun listTransactions(month: String): List<Transaction>
    suspend fun createTransaction(transaction: TransactionInput): Transaction

    /**
     * レシート画像を読み取り、取引の下書きを返す（登録はしない。フォームで確認してから createTransaction する）。
     * 形式不正・キー未設定（400）・読み取れない（422）・レート制限（429）等は [ApiException]（`serverMessage` に案内文）。
     */
    suspend fun scanReceipt(image: ReceiptImage): ReceiptDraft
    /**
     * チャットの発言を古い順に返す。`date`（`YYYY-MM-DD`・端末のローカル暦日）を省くとサーバーの今日の分
     * （チャット欄は毎日 0 時に空になる）。過去の会話の閲覧では日付を指定する。
     */
    suspend fun listChatMessages(date: String? = null): List<ChatMessage>

    /** チャットの発言がある日（`YYYY-MM-DD`）を新しい順に返す（過去の会話の日付選択用）。 */
    suspend fun listChatDays(): List<String>

    /**
     * メッセージ（本文と添付）を送り、エージェントの応答が届くまで待って返す（`202` + 履歴のポーリング）。本文が空でも
     * 添付があれば送れる。数十秒〜数分かかりうる。同期的に拒否された場合（空・キー未設定 400 / 処理中 409 /
     * 大きすぎる 413 / レート制限 429）は [ApiException]（`serverMessage` に案内文）で即座に失敗する。
     * 待ちきれなければ [ChatReplyTimeoutException]。`onActivity` で待機中の進行状況（ツール実行中など）を受け取れる。
     * `replyToId` は返信先の発言の id、`onAccepted` は保存した自分の発言の id を受け取る。
     */
    suspend fun sendChatMessage(
        content: String,
        attachments: List<ChatAttachment> = emptyList(),
        onTick: ChatPollTick? = null,
        onActivity: ChatActivityListener? = null,
        replyToId: String? = null,
        onAccepted: ((String) -> Unit)? = null,
    ): ChatMessage

    /**
     * 応答待ちのターンを取り消す（間違えて送ったとき）。サーバーはターンを止めて取り消した旨の通知を履歴に残すので、
     * 待っている [sendChatMessage] / [waitForChatReply] はそれを応答として受け取って終わる。取り消せたら true。
     */
    suspend fun cancelChatTurn(): Boolean

    /** 送信済みだが応答待ちのターン（再起動後など）の応答を待つ。`sinceId` は最後に見えた id。 */
    suspend fun waitForChatReply(
        sinceId: String,
        onTick: ChatPollTick? = null,
        onActivity: ChatActivityListener? = null,
    ): ChatMessage

    /** デイリータイムライン（その日の計画と記録）。`date` は `YYYY-MM-DD`。 */
    suspend fun getTimelineDay(date: String): TimelineDay

    /** `date` の前後で計画か記録のある最寄りの日。 */
    suspend fun getTimelineNeighbors(date: String): TimelineNeighbors
    suspend fun addTimelinePlan(plan: TimelinePlanInput)
    suspend fun updateTimelinePlan(id: Long, plan: TimelinePlanInput)
    suspend fun deleteTimelinePlan(id: Long)
    suspend fun addTimelineRecord(record: TimelineRecordInput)
    suspend fun uploadTimelineMedia(media: TimelineMediaInput)
    suspend fun deleteTimelineRecord(id: Long)

    /** 記録の写真・動画のパス（`ApiClient.resolve` で URL にする。同じオリジンなので認証ヘッダーが付く）。 */
    fun timelineMediaPath(filename: String): String = "/api/timeline/media/${q(filename)}"

    /** エージェントの読み上げの声（管理画面の Bot の「声」で選んだもの）。選ばれていなければ null。 */
    suspend fun getAgentVoice(): Voice?

    /** その声の話者条件の本体（f32 リトルエンディアン）。 */
    suspend fun getAgentVoiceState(): ByteArray
}

private fun q(value: String) = URLEncoder.encode(value, "UTF-8")

/**
 * HTTP の URL・req/res 形式はこのクラスだけが知る（clients/pwa/src/api/httpAdapter.ts と同じ対応）。
 * `/api/client/...` には [agentId] の Bot の `botId` を付ける（サーバーは未指定を 403 にする）。画面からは
 * `AppContainer.gatewayFor` で作り、1 つの Bot に固定して使う。
 * 読み上げの声も Bot ごと（`/api/client/voice`）。
 */
class HttpAgentGateway(
    private val api: ApiClient,
    private val agentId: () -> String = { "" },
) : AgentGateway {
    private fun c(path: String) = withAgent(path, agentId())

    override suspend fun getCurrentUser(): SessionUser? = try {
        api.get<MeResponse>("/api/me").user
    } catch (e: ApiException) {
        if (e.status == 401) null else throw e
    }

    override suspend fun getHealth(): HealthStatus = api.get(c("/api/client/status"))
    override suspend fun getSettings(): AgentSettings = api.get(c("/api/client/settings"))
    override suspend fun saveSettings(settings: AgentSettings): AgentSettings = api.send("PUT", c("/api/client/settings"), settings)
    override suspend fun startGoogleAuthorization(): String = api.get<GoogleAuthUrlResponse>("/api/settings/google/oauth/url").url
    override suspend fun getSharedNote(): SharedNote = api.get(c("/api/client/shared-note"))
    override suspend fun saveSharedNote(note: SharedNoteInput): SharedNote = api.send("PUT", c("/api/client/shared-note"), note)
    override suspend fun listTodos(): List<Todo> = api.get(c("/api/client/todos"))
    override suspend fun createTodo(todo: TodoInput): Todo = api.send("POST", c("/api/client/todos"), todo)
    override suspend fun updateTodo(id: String, patch: TodoPatch): Todo = api.send("PATCH", c("/api/client/todos/${q(id)}"), patch)
    override suspend fun listCalendarEvents(from: String, to: String): List<CalendarEvent> =
        api.get(c("/api/client/calendar/events?from=${q(from)}&to=${q(to)}"))
    override suspend fun createCalendarEvent(event: NewCalendarEvent): CalendarEvent =
        api.send("POST", c("/api/client/calendar/events"), event)
    override suspend fun getFinanceSummary(month: String): FinanceSummary = api.get(c("/api/client/finance/summary?month=${q(month)}"))
    override suspend fun listTransactions(month: String): List<Transaction> = api.get(c("/api/client/finance/transactions?month=${q(month)}"))
    override suspend fun createTransaction(transaction: TransactionInput): Transaction =
        api.send("POST", c("/api/client/finance/transactions"), transaction)
    override suspend fun scanReceipt(image: ReceiptImage): ReceiptDraft =
        api.send("POST", c("/api/client/finance/receipt"), image, slow = true)
    override suspend fun listChatMessages(date: String?): List<ChatMessage> =
        api.get(c(if (date == null) "/api/client/chat/messages" else "/api/client/chat/messages?date=${q(date)}"))
    override suspend fun listChatDays(): List<String> = api.get(c("/api/client/chat/days"))

    /** 応答待ちのポーリング: `sinceId` より後の発言を日付に関係なく取る（0 時をまたいだ応答も拾う）。 */
    private suspend fun listChatMessagesAfter(sinceId: String): List<ChatMessage> =
        api.get(c("/api/client/chat/messages?sinceId=${q(sinceId)}"))

    private suspend fun getChatActivity(): ChatActivity = api.get(c("/api/client/chat/activity"))

    override suspend fun sendChatMessage(
        content: String,
        attachments: List<ChatAttachment>,
        onTick: ChatPollTick?,
        onActivity: ChatActivityListener?,
        replyToId: String?,
        onAccepted: ((String) -> Unit)?,
    ): ChatMessage {
        val accepted = postChatMessage(content, attachments, replyToId)
        accepted.messageId?.let { onAccepted?.invoke(it) }
        return pollForChatReply({ listChatMessagesAfter(accepted.sinceId) }, accepted.sinceId, onTick, getActivity = ::getChatActivity, onActivity = onActivity)
    }

    /**
     * メッセージを送るだけで、応答は待たない（`202` の `sinceId` を返す）。時計からの指示の中継のように、送信と
     * 応答待ち（[waitForChatReply]）を分けて行う（途中で止められたら待つところから再開する）ときに使う。
     */
    suspend fun postChatMessage(
        content: String,
        attachments: List<ChatAttachment> = emptyList(),
        replyToId: String? = null,
    ): ChatSendAccepted =
        api.send("POST", c("/api/client/chat/messages"), ChatSendInput(content, attachments, replyToId), slow = attachments.isNotEmpty())

    override suspend fun cancelChatTurn(): Boolean =
        api.send<JsonObject, ChatCancelResult>("POST", c("/api/client/chat/cancel"), JsonObject(emptyMap())).cancelled

    override suspend fun getTimelineDay(date: String): TimelineDay = api.get(c("/api/timeline/day?date=${q(date)}"))
    override suspend fun getTimelineNeighbors(date: String): TimelineNeighbors = api.get(c("/api/timeline/neighbors?date=${q(date)}"))
    override suspend fun addTimelinePlan(plan: TimelinePlanInput) = timelinePost("/api/timeline/plan", planJson(plan, id = null))
    override suspend fun updateTimelinePlan(id: Long, plan: TimelinePlanInput) = timelinePost("/api/timeline/plan/update", planJson(plan, id))
    override suspend fun deleteTimelinePlan(id: Long) = timelinePost("/api/timeline/plan/delete", idJson(id))
    override suspend fun addTimelineRecord(record: TimelineRecordInput) {
        api.send<TimelineRecordInput, TimelineWriteResult>("POST", c("/api/timeline/record"), record)
    }
    override suspend fun uploadTimelineMedia(media: TimelineMediaInput) {
        api.send<TimelineMediaInput, TimelineWriteResult>("POST", c("/api/timeline/media"), media, slow = true)
    }
    override suspend fun deleteTimelineRecord(id: Long) = timelinePost("/api/timeline/record/delete", idJson(id))

    private suspend fun timelinePost(path: String, body: JsonObject) {
        api.send<JsonObject, TimelineWriteResult>("POST", c(path), body)
    }

    private fun idJson(id: Long) = buildJsonObject { put("id", JsonPrimitive(id)) }

    /**
     * 計画の本文。編集では空にした欄も消せるよう、時刻・移動は null を、説明は空文字を明示して送る
     * （省くとサーバーは「変更しない」と扱う。`AppJson` は null の項目を省くので JsonObject で組む）。
     */
    private fun planJson(plan: TimelinePlanInput, id: Long?) = buildJsonObject {
        if (id != null) put("id", JsonPrimitive(id))
        put("date", JsonPrimitive(plan.date))
        put("type", JsonPrimitive(plan.type.value))
        put("title", JsonPrimitive(plan.title))
        put("description", JsonPrimitive(plan.description.orEmpty()))
        put("startTime", plan.startTime?.let(::JsonPrimitive) ?: JsonNull)
        put("endTime", plan.endTime?.let(::JsonPrimitive) ?: JsonNull)
        put("transitFrom", plan.transitFrom?.let(::JsonPrimitive) ?: JsonNull)
        put("transitTo", plan.transitTo?.let(::JsonPrimitive) ?: JsonNull)
        put("transitLine", plan.transitLine?.let(::JsonPrimitive) ?: JsonNull)
    }

    override suspend fun waitForChatReply(sinceId: String, onTick: ChatPollTick?, onActivity: ChatActivityListener?): ChatMessage =
        pollForChatReply({ listChatMessagesAfter(sinceId) }, sinceId, onTick, getActivity = ::getChatActivity, onActivity = onActivity)

    override suspend fun getAgentVoice(): Voice? = api.get(c("/api/client/voice"))
    override suspend fun getAgentVoiceState(): ByteArray = api.requestBytes(c("/api/client/voice/state"))
}
