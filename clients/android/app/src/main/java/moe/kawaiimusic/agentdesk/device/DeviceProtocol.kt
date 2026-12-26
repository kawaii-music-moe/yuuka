package moe.kawaiimusic.agentdesk.device

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject

/**
 * 端末連携の API 契約（crates/yuuka-device）。
 *
 * - `GET /api/client/device/events?boot=&after=&wait=&caps=` → [PollResponse]（FCM で起こされたら `wait=0` で読む）
 * - `POST /api/client/device/commands/{id}` ← [CommandResult]
 * - `GET /api/client/device/push-config` → [PushConfig]
 * - `PUT /api/client/device/push` ← [PushRegistrationBody] / `DELETE /api/client/device/push`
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

/** イベントを読むパス（`waitSeconds` だけ新しいイベントを待つ。0 なら待たない）。 */
fun pollPath(boot: String?, after: Long?, waitSeconds: Int, caps: List<String>): String = buildString {
    append("/api/client/device/events?wait=").append(waitSeconds)
    append("&caps=").append(java.net.URLEncoder.encode(caps.joinToString(","), "UTF-8"))
    if (boot != null && after != null) {
        append("&boot=").append(java.net.URLEncoder.encode(boot, "UTF-8"))
        append("&after=").append(after)
    }
}

/** `GET /api/client/device/push-config`。アプリが Firebase を初期化する値（どれも秘密ではない）。 */
@Serializable
data class PushConfig(
    val enabled: Boolean,
    val projectId: String? = null,
    val applicationId: String? = null,
    val apiKey: String? = null,
    val senderId: String? = null,
)

/** `PUT /api/client/device/push`。この端末の FCM トークンと、許可している機能。 */
@Serializable
data class PushRegistrationBody(val token: String, val caps: List<String>)
