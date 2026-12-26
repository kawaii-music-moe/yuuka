package moe.kawaiimusic.agentdesk.device

import android.content.Context
import android.os.SystemClock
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
import moe.kawaiimusic.agentdesk.alarm.Alarm
import moe.kawaiimusic.agentdesk.alarm.AlarmStore
import moe.kawaiimusic.agentdesk.alarm.isoTrigger
import moe.kawaiimusic.agentdesk.alarm.repeatText
import moe.kawaiimusic.agentdesk.appContainer
import moe.kawaiimusic.agentdesk.data.AppJson
import moe.kawaiimusic.agentdesk.data.fetchAgents
import moe.kawaiimusic.agentdesk.util.ignoringFailure
import java.time.LocalDate
import java.time.format.DateTimeParseException
import java.util.concurrent.ConcurrentHashMap

/**
 * サーバーに積まれた端末向けイベントを読んで処理する（FCM で起こされたとき・アプリを開いたとき）。
 *
 * `GET /api/client/device/events` を待たずに（`wait=0`）一度だけ読み、届いたものを処理する:
 * - お知らせ（リマインド・予定・定期タスク）→ 通知し、開いているチャット画面にも知らせる
 * - チャットの返信 → アプリが前面にいなければ通知（時計から頼まれた返事は時計の作業に任せる。[WatchReplies]）
 * - コマンド（位置情報・アラーム）→ 端末で実行して結果を返す
 *
 * 同時に読むと同じイベントを二重に処理するので、プロセス内で 1 つずつ読む。途中で打ち切られても済んだものを
 * 繰り返さないよう、カーソルは 1 件ごとに進める（[handleEach]）。
 */
class DeviceEventProcessor(context: Context) {
    private val app = context.applicationContext
    private val container get() = app.appContainer
    private val settings = DeviceSettings(app)

    /**
     * 届いているイベントを読んで処理する。初めて読むとき（カーソルが無いとき）は、いまのカーソルを覚えるだけ。
     *
     * @throws moe.kawaiimusic.agentdesk.data.ApiException 読めなかったとき（401 はログアウト済み）。
     */
    suspend fun fetchAndHandle() {
        // ほかの読み込みが終わるのを待つ時間も、持ち時間に含める。
        val deadline = SystemClock.elapsedRealtime() + WAKE_BUDGET_MS
        lock.withLock {
            if (container.tokenStore.get() == null) return
            val saved = settings.cursor
            val path = pollPath(saved?.first, saved?.second, 0, settings.capabilities())
            val response = container.api.request(path, { AppJson.decodeFromString<PollResponse>(it) })
            response.handleEach(
                handle = { handle(it, deadline) },
                saveCursor = { settings.cursor = response.bootId to it },
                report = ::report,
            )
        }
    }

    /** イベントを 1 件処理する。コマンドなら、サーバーへ返す結果を返す。 */
    private suspend fun handle(event: DeviceEvent, deadline: Long): CommandResult? {
        when (event.kind) {
            DeviceEvent.NOTIFICATION -> {
                // サーバーはお知らせをチャット履歴にも残しているので、開いているチャット画面に出す。
                ChatSignals.emitNotice(event.botId.orEmpty())
                if (settings.notifyNotices) {
                    AppNotifications.notice(app, event.botId.orEmpty(), event.title ?: "お知らせ", event.body.orEmpty())
                }
            }
            DeviceEvent.CHAT_REPLY -> {
                val botId = event.botId.orEmpty()
                val preview = event.preview.orEmpty()
                if (!WatchReplies.take(botId, preview) && settings.notifyReplies && !AppVisibility.inForeground) {
                    AppNotifications.reply(app, botId, agentName(botId), preview)
                }
            }
            DeviceEvent.COMMAND -> if (event.id != null) {
                return runCommand(event.name.orEmpty(), event.params ?: JsonObject(emptyMap()), deadline)
            }
        }
        return null
    }

    private suspend fun agentName(botId: String): String {
        agentNames[botId]?.let { return it }
        container.agentStore.agents.forEach { agentNames[it.id] = it.name }
        if (!agentNames.containsKey(botId)) {
            ignoringFailure { fetchAgents(container.api).forEach { agentNames[it.id] = it.name } }
        }
        return agentNames[botId] ?: "エージェント"
    }

    private suspend fun runCommand(name: String, params: JsonObject, deadline: Long): CommandResult = try {
        CommandResult(ok = true, data = execute(name, params, deadline))
    } catch (e: CancellationException) {
        throw e
    } catch (e: CommandException) {
        CommandResult(ok = false, error = e.message)
    } catch (_: Exception) {
        CommandResult(ok = false, error = "端末でエラーが発生しました。")
    }

    private suspend fun report(command: DeviceEvent, result: CommandResult) {
        // 待っている側が諦めた（404）・通信の失敗は無視する。エージェント側は時間切れとして扱う。
        ignoringFailure {
            container.api.request(
                "/api/client/device/commands/${command.id}",
                { },
                method = "POST",
                body = AppJson.encodeToString(CommandResult.serializer(), result),
            )
        }
    }

    private suspend fun execute(name: String, params: JsonObject, deadline: Long): JsonElement = when (name) {
        "getLocation" -> {
            if (!settings.locationSharing) throw CommandException("利用者が位置情報の共有をオフにしています。")
            if (!settings.locationPermitted()) throw CommandException("端末で位置情報の利用が許可されていません（「常に許可」が必要です）。")
            LocationReader(app).read(deadline - REPORT_MS)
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

        /** コマンドの結果をサーバーへ返すために残しておく時間。 */
        const val REPORT_MS = 2_000L
    }
}

/** 起こされてから処理に使う時間（高優先度の FCM で動ける間に収める）。位置情報の測定もこの中で終える。 */
internal const val WAKE_BUDGET_MS = 18_000L

/**
 * 届いたイベントを順に処理し、1 件済むごとにカーソルを進める。途中で打ち切られたら、次は済んでいないものから始まる。
 *
 * コマンドの結果を返す通信（[report]）は、カーソルを進めてから行う。先に行うと、その間に打ち切られたときに
 * 次回もう一度実行してしまう（アラームが二重に登録される）。
 */
internal suspend fun PollResponse.handleEach(
    handle: suspend (DeviceEvent) -> CommandResult?,
    saveCursor: (Long) -> Unit,
    report: suspend (DeviceEvent, CommandResult) -> Unit,
) {
    for (event in events) {
        val result = handle(event)
        saveCursor(event.seq)
        if (result != null) report(event, result)
    }
    // この端末に配られなかったもの（期限切れのコマンドなど）の分まで進める。
    saveCursor(cursor)
}
