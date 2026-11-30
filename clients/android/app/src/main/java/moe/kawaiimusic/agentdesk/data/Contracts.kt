package moe.kawaiimusic.agentdesk.data

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

// client/pwa/src/api/contracts.ts と同じ契約（`/api/client/*`・バックエンドは crates/yuuka-client-api）。
// 片方を変えたらもう片方も揃えること。

@Serializable
data class HealthStatus(val status: String, val service: String, val checkedAt: String) {
    val ok: Boolean get() = status == "ok"
}

@Serializable
data class AgentSettings(
    val googleConnected: Boolean,
    val googleAccount: String? = null,
    val model: String,
    val persona: String,
)

@Serializable
data class SharedNote(val id: String, val title: String, val body: String, val updatedAt: String)

@Serializable
data class SharedNoteInput(val title: String, val body: String)

@Serializable
data class Todo(
    val id: String,
    val title: String,
    val dueDate: String? = null,
    val completed: Boolean,
    val list: String,
)

@Serializable
data class TodoInput(val title: String, val dueDate: String? = null, val list: String)

@Serializable
data class TodoPatch(val completed: Boolean)

@Serializable
data class CalendarEvent(
    val id: String,
    val title: String,
    val startsAt: String,
    val endsAt: String,
    val calendar: String,
    val color: String,
)

@Serializable
enum class TransactionKind {
    @SerialName("income") Income,
    @SerialName("expense") Expense,
}

@Serializable
data class Transaction(
    val id: String,
    val date: String,
    val category: String,
    val description: String,
    val amount: Long,
    val kind: TransactionKind,
)

@Serializable
data class TransactionInput(
    val date: String,
    val category: String,
    val description: String,
    val amount: Long,
    val kind: TransactionKind,
)

@Serializable
data class FinanceSummary(val income: Long, val expense: Long, val balance: Long, val month: String)

@Serializable
enum class ReferenceType {
    @SerialName("todo") Todo,
    @SerialName("calendar") Calendar,
    @SerialName("finance") Finance,
    @SerialName("note") Note,
}

@Serializable
data class ChatReference(
    val type: ReferenceType,
    val id: String? = null,
    val title: String,
    val description: String,
    val href: String,
    val meta: String? = null,
)

/** リッチ返信の埋め込みフィールド（Discord Embed 相当）。 */
@Serializable
data class ChatEmbedField(val name: String, val value: String, val inline: Boolean = false)

/** リッチ返信の埋め込み。`color` は 0xRRGGBB の数値。すべて省略可能。 */
@Serializable
data class ChatEmbed(
    val title: String? = null,
    val description: String? = null,
    val color: Long? = null,
    val fields: List<ChatEmbedField>? = null,
    val footer: String? = null,
)

/** リッチ返信のファイル添付。`url` は認証必須・所有者スコープの同一オリジン相対パス。 */
@Serializable
data class ChatFile(val id: String, val name: String, val mimeType: String, val url: String) {
    val isImage: Boolean get() = mimeType.startsWith("image/")
}

@Serializable
enum class ChatRole {
    @SerialName("user") User,
    @SerialName("agent") Agent,
}

@Serializable
data class ChatMessage(
    val id: String,
    val role: ChatRole,
    val content: String,
    val createdAt: String,
    val references: List<ChatReference>? = null,
    val embeds: List<ChatEmbed>? = null,
    val files: List<ChatFile>? = null,
)

@Serializable
data class ChatSendInput(val content: String)

/** `POST /api/client/chat/messages` の `202 Accepted` 応答。 */
@Serializable
data class ChatSendAccepted(val status: String, val sinceId: String)

/** `GET /api/me` の `user`。 */
@Serializable
data class SessionUser(val discordId: String, val username: String, val role: String) {
    val isAdmin: Boolean get() = role == "admin"
}

@Serializable
data class MeResponse(val user: SessionUser)

@Serializable
data class GoogleAuthUrlResponse(val success: Boolean = true, val url: String)
