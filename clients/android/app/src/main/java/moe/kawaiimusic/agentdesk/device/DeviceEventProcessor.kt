package moe.kawaiimusic.agentdesk.device

import android.content.Context
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import moe.kawaiimusic.agentdesk.AgentDeskApplication
import moe.kawaiimusic.agentdesk.alarm.Alarm
import moe.kawaiimusic.agentdesk.alarm.AlarmStore
import moe.kawaiimusic.agentdesk.alarm.isoTrigger
import moe.kawaiimusic.agentdesk.alarm.repeatText
import moe.kawaiimusic.agentdesk.data.AppJson
import moe.kawaiimusic.agentdesk.data.BotsResponse
import moe.kawaiimusic.agentdesk.data.toAgents
import java.time.LocalDate
import java.time.format.DateTimeParseException
import java.util.concurrent.ConcurrentHashMap

/**
 * サーバーに積まれた端末向けイベントを読んで処理する（FCM で起こされたとき・アプリを開いたとき）。
 *
 * `GET /api/client/device/events` を待たずに（`wait=0`）一度だけ読み、届いたものを処理する:
 * - お知らせ（リマインド・予定・定期タスク）→ 通知し、開いているチャット画面にも知らせる
 * - チャットの返信 → アプリが前面にいなければ通知
 * - コマンド（位置情報・アラーム）→ 端末で実行して結果を返す
 *
 * 同時に読むと同じイベントを二重に処理するので、プロセス内で 1 つずつ読む。
 */
class DeviceEventProcessor(context: Context) {
    private val app = context.applicationContext
    private val container get() = (app as AgentDeskApplication).container
    private val settings = DeviceSettings(app)

    /**
     * 届いているイベントを読んで処理する。初めて読むとき（カーソルが無いとき）は、いまのカーソルを覚えるだけ。
     *
     * @throws moe.kawaiimusic.agentdesk.data.ApiException 読めなかったとき（401 はログアウト済み）。
     */
    suspend fun fetchAndHandle() = lock.withLock {
        if (container.tokenStore.get() == null) return@withLock
        val saved = settings.cursor
        val path = pollPath(saved?.first, saved?.second, 0, settings.capabilities())
        val response = container.api.request(path, { AppJson.decodeFromString<PollResponse>(it) })
        response.events.forEach { handle(it) }
        settings.cursor = response.bootId to response.cursor
    }

    private suspend fun handle(event: DeviceEvent) {
        when (event.kind) {
            DeviceEvent.NOTIFICATION -> {
                // サーバーはお知らせをチャット履歴にも残しているので、開いているチャット画面に出す。
                ChatSignals.emitNotice(event.botId.orEmpty())
                if (settings.notifyNotices) {
                    AppNotifications.notice(app, event.botId.orEmpty(), event.title ?: "お知らせ", event.body.orEmpty())
                }
            }
            DeviceEvent.CHAT_REPLY -> if (settings.notifyReplies && !AppVisibility.inForeground) {
                val botId = event.botId.orEmpty()
                AppNotifications.reply(app, botId, agentName(botId), event.preview.orEmpty())
            }
            DeviceEvent.COMMAND -> {
                val id = event.id ?: return
                respond(id, event.name.orEmpty(), event.params ?: JsonObject(emptyMap()))
            }
        }
    }

    private suspend fun agentName(botId: String): String {
        agentNames[botId]?.let { return it }
        container.agentStore.agents.forEach { agentNames[it.id] = it.name }
        if (!agentNames.containsKey(botId)) {
            try {
                toAgents(container.api.get<BotsResponse>("/api/bots").bots).forEach { agentNames[it.id] = it.name }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
            }
        }
        return agentNames[botId] ?: "エージェント"
    }

    private suspend fun respond(id: String, name: String, params: JsonObject) {
        val result = try {
            CommandResult(ok = true, data = execute(name, params))
        } catch (e: CancellationException) {
            throw e
        } catch (e: CommandException) {
            CommandResult(ok = false, error = e.message)
        } catch (_: Exception) {
            CommandResult(ok = false, error = "端末でエラーが発生しました。")
        }
        try {
            container.api.request(
                "/api/client/device/commands/$id",
                { },
                method = "POST",
                body = AppJson.encodeToString(CommandResult.serializer(), result),
            )
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            // 待っている側が諦めた（404）・通信の失敗。エージェント側は時間切れとして扱う。
        }
    }

    private suspend fun execute(name: String, params: JsonObject): JsonElement = when (name) {
        "getLocation" -> {
            if (!settings.locationSharing) throw CommandException("利用者が位置情報の共有をオフにしています。")
            if (!settings.locationPermitted()) throw CommandException("端末で位置情報の利用が許可されていません（「常に許可」が必要です）。")
            LocationReader(app).read()
        }
        "setAlarm" -> setAlarm(params)
        "listAlarms" -> buildJsonObject {
            val store = AlarmStore.get(app)
            put("alarms", JsonArray(store.alarms.value.map { alarmJson(it, store.nextTrigger(it)) }))
        }
        "deleteAlarm" -> {
            val id = params["id"]?.jsonPrimitive?.longOrNull ?: throw CommandException("アラームの ID がありません。")
            if (!AlarmStore.get(app).delete(id)) throw CommandException("ID $id のアラームはありません。")
            buildJsonObject { put("id", id) }
        }
        else -> throw CommandException("この端末のアプリは「$name」に対応していません（アプリを更新してください）。")
    }

    private fun setAlarm(params: JsonObject): JsonElement {
        val hour = params["hour"]?.jsonPrimitive?.intOrNull?.takeIf { it in 0..23 } ?: throw CommandException("時刻が不正です。")
        val minute = params["minute"]?.jsonPrimitive?.intOrNull?.takeIf { it in 0..59 } ?: throw CommandException("時刻が不正です。")
        val date = (params["date"] as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotBlank() }
        if (date != null) {
            try {
                LocalDate.parse(date)
            } catch (_: DateTimeParseException) {
                throw CommandException("日付が不正です: $date")
            }
        }
        val days = (params["days"] as? JsonArray)?.mapNotNull { it.jsonPrimitive.intOrNull }?.filter { it in 1..7 }?.distinct()?.sorted().orEmpty()
        val label = (params["label"] as? JsonPrimitive)?.contentOrNull.orEmpty().take(60)
        val store = AlarmStore.get(app)
        val candidate = Alarm(id = 0, hour = hour, minute = minute, days = days, date = date, label = label)
        if (store.nextTrigger(candidate) == null) throw CommandException("その日時はもう過ぎています。")
        val created = store.add(candidate)
        return alarmJson(created, store.nextTrigger(created))
    }

    private fun alarmJson(alarm: Alarm, next: Long?): JsonObject = buildJsonObject {
        put("id", alarm.id)
        put("time", alarm.timeText)
        put("label", alarm.label)
        put("enabled", alarm.enabled)
        put("repeat", alarm.repeatText())
        if (next != null) put("nextTriggerAt", isoTrigger(next))
    }

    private companion object {
        val lock = Mutex()
        val agentNames = ConcurrentHashMap<String, String>()
    }
}
