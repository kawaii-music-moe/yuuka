package moe.kawaiimusic.agentdesk.data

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
    suspend fun listChatMessages(): List<ChatMessage>

    /**
     * メッセージ（本文と添付）を送り、エージェントの応答が届くまで待って返す（`202` + 履歴のポーリング）。本文が空でも
     * 添付があれば送れる。数十秒〜数分かかりうる。同期的に拒否された場合（空・キー未設定 400 / 処理中 409 /
     * 大きすぎる 413 / レート制限 429）は [ApiException]（`serverMessage` に案内文）で即座に失敗する。
     * 待ちきれなければ [ChatReplyTimeoutException]。`onActivity` で待機中の進行状況（ツール実行中など）を受け取れる。
     */
    suspend fun sendChatMessage(
        content: String,
        attachments: List<ChatAttachment> = emptyList(),
        onTick: ChatPollTick? = null,
        onActivity: ChatActivityListener? = null,
    ): ChatMessage

    /** 送信済みだが応答待ちのターン（再起動後など）の応答を待つ。`sinceId` は最後に見えた id。 */
    suspend fun waitForChatReply(
        sinceId: String,
        onTick: ChatPollTick? = null,
        onActivity: ChatActivityListener? = null,
    ): ChatMessage

    /** 音声チャットの声（ユーザー本人のもの・エージェントに依らない）。 */
    suspend fun listVoices(): List<Voice>

    /** 声の話者条件の本体（f32 リトルエンディアン）。 */
    suspend fun getVoiceState(id: String): ByteArray

    /** 声を保存する。保存数の上限（409）などは [ApiException]。 */
    suspend fun createVoice(voice: NewVoice): Voice
    suspend fun updateVoice(id: String, patch: VoicePatch): Voice
    suspend fun deleteVoice(id: String)
}

private fun q(value: String) = URLEncoder.encode(value, "UTF-8")

/**
 * HTTP の URL・req/res 形式はこのクラスだけが知る（clients/pwa/src/api/httpAdapter.ts と同じ対応）。
 * `/api/client/...` は選択中エージェントの `botId` を付ける（サーバーは未指定を 403 にする）。声だけは
 * ユーザー本人のものなので付けない。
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
    override suspend fun listChatMessages(): List<ChatMessage> = api.get(c("/api/client/chat/messages"))

    private suspend fun getChatActivity(): ChatActivity = api.get(c("/api/client/chat/activity"))

    override suspend fun sendChatMessage(
        content: String,
        attachments: List<ChatAttachment>,
        onTick: ChatPollTick?,
        onActivity: ChatActivityListener?,
    ): ChatMessage {
        val accepted: ChatSendAccepted =
            api.send("POST", c("/api/client/chat/messages"), ChatSendInput(content, attachments), slow = attachments.isNotEmpty())
        return pollForChatReply(::listChatMessages, accepted.sinceId, onTick, getActivity = ::getChatActivity, onActivity = onActivity)
    }

    override suspend fun waitForChatReply(sinceId: String, onTick: ChatPollTick?, onActivity: ChatActivityListener?): ChatMessage =
        pollForChatReply(::listChatMessages, sinceId, onTick, getActivity = ::getChatActivity, onActivity = onActivity)

    override suspend fun listVoices(): List<Voice> = api.get("/api/client/voices")
    override suspend fun getVoiceState(id: String): ByteArray = api.requestBytes("/api/client/voices/${q(id)}/state")
    override suspend fun createVoice(voice: NewVoice): Voice = api.send("POST", "/api/client/voices", voice)
    override suspend fun updateVoice(id: String, patch: VoicePatch): Voice = api.send("PATCH", "/api/client/voices/${q(id)}", patch)
    override suspend fun deleteVoice(id: String) {
        api.request("/api/client/voices/${q(id)}", { }, method = "DELETE")
    }
}
