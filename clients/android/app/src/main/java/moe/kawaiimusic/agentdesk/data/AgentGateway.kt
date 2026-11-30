package moe.kawaiimusic.agentdesk.data

import java.net.URLEncoder

/** UI が依存する唯一の API 契約（client/pwa/src/api/gateway.ts と同じ）。バックエンド変更時は adapter だけを変更する。 */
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
    suspend fun getFinanceSummary(month: String): FinanceSummary
    suspend fun listTransactions(month: String): List<Transaction>
    suspend fun createTransaction(transaction: TransactionInput): Transaction
    suspend fun listChatMessages(): List<ChatMessage>

    /**
     * メッセージを送り、エージェントの応答が届くまで待って返す（`202` + 履歴のポーリング）。数十秒〜数分
     * かかりうる。同期的に拒否された場合（空・キー未設定 400 / 処理中 409 / レート制限 429）は
     * [ApiException]（`serverMessage` に案内文）で即座に失敗する。待ちきれなければ [ChatReplyTimeoutException]。
     */
    suspend fun sendChatMessage(content: String, onTick: ChatPollTick? = null): ChatMessage

    /** 送信済みだが応答待ちのターン（再起動後など）の応答を待つ。`sinceId` は最後に見えた id。 */
    suspend fun waitForChatReply(sinceId: String, onTick: ChatPollTick? = null): ChatMessage
}

private fun q(value: String) = URLEncoder.encode(value, "UTF-8")

/**
 * HTTP の URL・req/res 形式はこのクラスだけが知る（clients/pwa/src/api/httpAdapter.ts と同じ対応）。
 * `/api/client/...` はすべて選択中エージェントの `botId` を付ける（サーバーは未指定を 403 にする）。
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
    override suspend fun getFinanceSummary(month: String): FinanceSummary = api.get(c("/api/client/finance/summary?month=${q(month)}"))
    override suspend fun listTransactions(month: String): List<Transaction> = api.get(c("/api/client/finance/transactions?month=${q(month)}"))
    override suspend fun createTransaction(transaction: TransactionInput): Transaction =
        api.send("POST", c("/api/client/finance/transactions"), transaction)
    override suspend fun listChatMessages(): List<ChatMessage> = api.get(c("/api/client/chat/messages"))

    override suspend fun sendChatMessage(content: String, onTick: ChatPollTick?): ChatMessage {
        val accepted: ChatSendAccepted = api.send("POST", c("/api/client/chat/messages"), ChatSendInput(content))
        return pollForChatReply(::listChatMessages, accepted.sinceId, onTick)
    }

    override suspend fun waitForChatReply(sinceId: String, onTick: ChatPollTick?): ChatMessage =
        pollForChatReply(::listChatMessages, sinceId, onTick)
}
