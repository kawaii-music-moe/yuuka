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
    /** 人間可読のカレンダー名（`calendar` には生の Google カレンダー ID が入り得る）。 */
    val calendarName: String? = null,
    val color: String,
)

/** 予定の追加。日時はローカル暦の `YYYY-MM-DDTHH:MM`。 */
@Serializable
data class NewCalendarEvent(
    val title: String,
    val startsAt: String,
    val endsAt: String? = null,
    val description: String? = null,
)

/** サーバーへ送るレシート画像（base64 本体と MIME）。 */
@Serializable
data class ReceiptImage(val imageBase64: String, val mimeType: String)

/** レシートから読み取った取引の下書き。読み取れなかった欄は null。 */
@Serializable
data class ReceiptDraft(
    val date: String? = null,
    val kind: TransactionKind = TransactionKind.Expense,
    val category: String = "",
    val description: String = "",
    val amount: Double? = null,
)

/** チャット送信の添付（base64）。 */
@Serializable
data class ChatAttachment(val name: String, val mimeType: String, val dataBase64: String)

/**
 * 読み上げの声（`GET /api/client/voice?botId=`・Irodori-TTS の話者条件）。Bot ごとに管理画面の「声」で作って選び、
 * その Bot と話す人全員が同じ声を聞く。話者条件の本体（f32 の tokens × 768）は `GET /api/client/voice/state?botId=`。
 */
@Serializable
data class Voice(
    val id: String,
    val name: String,
    val caption: String = "",
    /** `sample` は声のサンプルから、`design` はキャプションと声の番号から作った声。 */
    val source: String = "design",
    val seconds: Double = 0.0,
    val speakerModel: String = "",
    val tokens: Int = 0,
    val mask: List<Boolean> = emptyList(),
    /** その Bot の読み上げに使う声か（アプリが受け取るのは常に選択中の声）。 */
    val active: Boolean = false,
    val createdAt: String = "",
    val updatedAt: String = "",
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
    /** 何をした記録か（「予定を登録」等）。画面を開くだけのカードには無い。 */
    val meta: String? = null,
    /** 記録の日付（`YYYY-MM-DD`）。 */
    val date: String? = null,
)

/** 返信先の発言の引用（[content] は先頭だけ）。 */
@Serializable
data class ChatReplyTo(val id: String, val role: ChatRole, val content: String)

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
    /** リマインド・予定などの「お知らせ」をチャットにも残したもの（返信ではないので、応答待ちの完了とみなさない）。 */
    val notification: Boolean = false,
    /** 返信先（返信でない・返信先がもう無いときは null）。 */
    val replyTo: ChatReplyTo? = null,
)

@Serializable
data class ChatSendInput(
    val content: String,
    val attachments: List<ChatAttachment> = emptyList(),
    /** 返信先の発言の id。 */
    val replyToId: String? = null,
)

/** `POST /api/client/chat/messages` の `202 Accepted` 応答。 */
@Serializable
data class ChatSendAccepted(
    val status: String,
    val sinceId: String,
    /** 保存した自分の発言の id。 */
    val messageId: String? = null,
)

/**
 * 応答待ちの進行状況（`GET /api/client/chat/activity`）。`state` は `idle` / `thinking` / `writing` / `tool`。
 * `tool` はツール実行中（`state == "tool"`）だけ付くツール名。
 */
@Serializable
data class ChatActivity(val state: String, val tool: String? = null)

/**
 * 応答待ちの表示文（「ユウカが入力中...」「searchWebを呼び出し中...」・PWA の describeChatActivity と同じ）。
 * MCP のツールはサーバーが「{サーバー名}_{ツール名}」にして返す（例: 「notion_searchを呼び出し中...」）。
 */
fun describeChatActivity(agentName: String?, activity: ChatActivity?): String {
    val name = agentName?.trim()?.ifEmpty { null } ?: "エージェント"
    val tool = activity?.tool?.takeIf { activity.state == "tool" && it.isNotEmpty() }
    return if (tool != null) "${tool}を呼び出し中..." else "${name}が入力中..."
}

/** `GET /api/me` の `user`。 */
@Serializable
data class SessionUser(val discordId: String, val username: String, val role: String) {
    val isAdmin: Boolean get() = role == "admin"
}

@Serializable
data class MeResponse(val user: SessionUser)

@Serializable
data class GoogleAuthUrlResponse(val success: Boolean = true, val url: String)

/** `POST /api/client/chat/cancel`。取り消すターンがあったか。 */
@Serializable
data class ChatCancelResult(val cancelled: Boolean = false)

// デイリータイムライン（管理画面と共通の `/api/timeline/*`・`{ success, ... }` の封筒。項目名はサーバーの snake_case のまま）。

/** 計画の種類。 */
enum class TimelinePlanType(val value: String, val label: String) {
    Event("event", "イベント"),
    Task("task", "タスク"),
    Transit("transit", "移動"),
    Free("free", "フリー"),
    ;

    companion object {
        fun of(value: String): TimelinePlanType = entries.firstOrNull { it.value == value } ?: Event
    }
}

/** 記録の種類（`media` は写真・動画のアップロードで作る）。 */
enum class TimelineRecordType(val value: String, val label: String) {
    Memo("memo", "メモ"),
    Expense("expense", "支出"),
    TaskDone("task_done", "完了"),
    Media("media", "写真・動画"),
    Location("location", "場所"),
    ;

    companion object {
        fun of(value: String): TimelineRecordType? = entries.firstOrNull { it.value == value }
    }
}

/** 支出の記録の分類（管理画面と同じ）。 */
val TIMELINE_EXPENSE_CATEGORIES = listOf("食費", "交通費", "日用品", "娯楽", "医療費", "衣服", "通信費", "光熱費", "その他")

@Serializable
data class TimelinePlanBlock(
    val id: Long,
    val date: String,
    @SerialName("start_time") val startTime: String? = null,
    @SerialName("end_time") val endTime: String? = null,
    val type: String,
    val title: String,
    val description: String? = null,
    @SerialName("transit_from") val transitFrom: String? = null,
    @SerialName("transit_to") val transitTo: String? = null,
    @SerialName("transit_line") val transitLine: String? = null,
)

@Serializable
data class TimelineRecord(
    val id: Long,
    val date: String,
    @SerialName("recorded_at") val recordedAt: String? = null,
    val type: String,
    val title: String? = null,
    val content: String? = null,
    val amount: Double? = null,
    @SerialName("expense_category") val expenseCategory: String? = null,
    @SerialName("media_path") val mediaPath: String? = null,
    @SerialName("media_type") val mediaType: String? = null,
    val location: String? = null,
)

@Serializable
data class TimelineDay(val blocks: List<TimelinePlanBlock> = emptyList(), val records: List<TimelineRecord> = emptyList())

@Serializable
data class TimelineNeighbors(val prev: String? = null, val next: String? = null)

/** 計画の追加・編集。時刻は `HH:MM`。空の項目は null。 */
data class TimelinePlanInput(
    val date: String,
    val type: TimelinePlanType,
    val title: String,
    val startTime: String? = null,
    val endTime: String? = null,
    val description: String? = null,
    val transitFrom: String? = null,
    val transitTo: String? = null,
    val transitLine: String? = null,
)

/** 記録の追加（写真・動画は [TimelineMediaInput]）。 */
@Serializable
data class TimelineRecordInput(
    val date: String,
    val type: String,
    val title: String? = null,
    val content: String? = null,
    val location: String? = null,
    val amount: Double? = null,
    val category: String? = null,
)

/** 写真・動画の記録。`base64` はファイルの中身。 */
@Serializable
data class TimelineMediaInput(
    val date: String,
    val base64: String,
    val mimeType: String,
    val title: String? = null,
    val location: String? = null,
)

/** タイムラインの書き込み（`/api/timeline/plan` など）の応答（中身は使わない）。 */
@Serializable
data class TimelineWriteResult(val success: Boolean = true)
