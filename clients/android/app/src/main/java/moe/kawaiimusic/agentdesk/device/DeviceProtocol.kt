package moe.kawaiimusic.agentdesk.device

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject

/**
 * 端末連携の API 契約（crates/yuuka-device）。
 *
 * - `GET /api/client/device/events?boot=&after=&wait=&caps=` → [PollResponse]
 * - `POST /api/client/device/commands/{id}` ← [CommandResult]
 */
@Serializable
data class PollResponse(val bootId: String, val cursor: Long, val events: List<DeviceEvent> = emptyList())

/** イベント（`kind` で中身が変わるので、使う項目をすべて任意で持つ）。 */
@Serializable
data class DeviceEvent(
    val seq: Long,
    val kind: String,
    val title: String? = null,
    val body: String? = null,
    val botId: String? = null,
    val preview: String? = null,
    val id: String? = null,
    val name: String? = null,
    val params: JsonObject? = null,
) {
    companion object {
        const val NOTIFICATION = "notification"
        const val CHAT_REPLY = "chatReply"
        const val COMMAND = "command"
    }
}

@Serializable
data class CommandResult(val ok: Boolean, val data: JsonElement = JsonNull, val error: String? = null)

/** コマンドの失敗（[message] は利用者・エージェントへそのまま見せる文言）。 */
class CommandException(message: String) : Exception(message)

/** ロングポーリングのパス。 */
fun pollPath(boot: String?, after: Long?, waitSeconds: Int, caps: List<String>): String = buildString {
    append("/api/client/device/events?wait=").append(waitSeconds)
    append("&caps=").append(java.net.URLEncoder.encode(caps.joinToString(","), "UTF-8"))
    if (boot != null && after != null) {
        append("&boot=").append(java.net.URLEncoder.encode(boot, "UTF-8"))
        append("&after=").append(after)
    }
}
