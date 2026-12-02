package moe.kawaiimusic.agentdesk.device

import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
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
import moe.kawaiimusic.agentdesk.MainActivity
import moe.kawaiimusic.agentdesk.R
import moe.kawaiimusic.agentdesk.alarm.Alarm
import moe.kawaiimusic.agentdesk.alarm.AlarmStore
import moe.kawaiimusic.agentdesk.alarm.isoTrigger
import moe.kawaiimusic.agentdesk.alarm.repeatText
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.AppJson
import moe.kawaiimusic.agentdesk.data.BotsResponse
import moe.kawaiimusic.agentdesk.data.toAgents
import java.time.LocalDate
import java.time.format.DateTimeParseException

/**
 * サーバーとの常駐接続（FCM の代わり）。
 *
 * `GET /api/client/device/events` のロングポーリングを繰り返し、届いたイベントを処理する:
 * - お知らせ（リマインド・予定・定期タスク）→ 通知
 * - チャットの返信 → アプリが前面にいなければ通知
 * - コマンド（位置情報・アラーム）→ 端末で実行して結果を返す
 *
 * Android の決まりで、前景サービスとして「接続中」の通知を常に出す（重要度は最小）。ログアウト（401）で止まる。
 * 通信が切れたら待ち時間を延ばしながら再接続し、ネットワークが戻ったらすぐつなぎ直す。
 */
class DeviceLinkService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var loop: Job? = null
    private val retryNow = Channel<Unit>(Channel.CONFLATED)
    private val agentNames = mutableMapOf<String, String>()
    private lateinit var settings: DeviceSettings
    private var networkCallback: ConnectivityManager.NetworkCallback? = null

    private val container get() = (application as AgentDeskApplication).container

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        settings = DeviceSettings(this)
        AppNotifications.ensureChannels(this)
        ServiceCompat.startForeground(
            this,
            AppNotifications.ID_LINK,
            linkNotification(),
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0,
        )
        watchNetwork()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!settings.linkEnabled || container.tokenStore.get() == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (intent?.action == ACTION_REFRESH) {
            // 申告する機能（位置情報の共有など）が変わった。待っているポーリングを打ち切ってつなぎ直す。
            loop?.cancel()
            loop = null
        }
        if (loop?.isActive != true) loop = scope.launch { pollLoop() }
        return START_STICKY
    }

    private suspend fun pollLoop() {
        var failures = 0
        while (scope.isActive) {
            if (container.tokenStore.get() == null) {
                stopSelf()
                return
            }
            try {
                val saved = settings.cursor
                val path = pollPath(saved?.first, saved?.second, WAIT_SECONDS, settings.capabilities())
                val response = container.api.request(path, { AppJson.decodeFromString<PollResponse>(it) }, slow = true)
                response.events.forEach(::handle)
                settings.cursor = response.bootId to response.cursor
                failures = 0
            } catch (e: CancellationException) {
                throw e
            } catch (e: ApiException) {
                if (e.status == 401) {
                    // ログアウトした・トークンが失効した。
                    stopSelf()
                    return
                }
                failures++
                backoff(failures)
            } catch (_: Exception) {
                failures++
                backoff(failures)
            }
        }
    }

    private suspend fun backoff(failures: Int) {
        val delayMs = (1_000L shl (failures - 1).coerceIn(0, 6)).coerceAtMost(60_000L)
        withTimeoutOrNull(delayMs) { retryNow.receive() }
    }

    private fun handle(event: DeviceEvent) {
        when (event.kind) {
            DeviceEvent.NOTIFICATION -> if (settings.notifyNotices) {
                AppNotifications.notice(this, event.botId.orEmpty(), event.title ?: "お知らせ", event.body.orEmpty())
            }
            DeviceEvent.CHAT_REPLY -> if (settings.notifyReplies && !AppVisibility.inForeground) {
                val botId = event.botId.orEmpty()
                scope.launch {
                    AppNotifications.reply(this@DeviceLinkService, botId, agentName(botId), event.preview.orEmpty())
                }
            }
            DeviceEvent.COMMAND -> {
                val id = event.id ?: return
                scope.launch { respond(id, event.name.orEmpty(), event.params ?: JsonObject(emptyMap())) }
            }
        }
    }

    private suspend fun agentName(botId: String): String {
        agentNames[botId]?.let { return it }
        container.agentStore.agents.forEach { agentNames[it.id] = it.name }
        if (botId !in agentNames) {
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
            LocationReader(this).read()
        }
        "setAlarm" -> setAlarm(params)
        "listAlarms" -> buildJsonObject {
            val store = AlarmStore.get(this@DeviceLinkService)
            put("alarms", JsonArray(store.alarms.value.map { alarmJson(it, store.nextTrigger(it)) }))
        }
        "deleteAlarm" -> {
            val id = params["id"]?.jsonPrimitive?.longOrNull ?: throw CommandException("アラームの ID がありません。")
            if (!AlarmStore.get(this).delete(id)) throw CommandException("ID $id のアラームはありません。")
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
        val store = AlarmStore.get(this)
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

    private fun watchNetwork() {
        val cm = getSystemService(ConnectivityManager::class.java) ?: return
        val callback = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(network: Network) {
                retryNow.trySend(Unit)
            }
        }
        runCatching { cm.registerDefaultNetworkCallback(callback) }.onSuccess { networkCallback = callback }
    }

    private fun linkNotification() = NotificationCompat.Builder(this, AppNotifications.CHANNEL_LINK)
        .setSmallIcon(R.drawable.ic_launcher_monochrome)
        .setContentTitle("Yuuka に接続中")
        .setContentText("通知・位置情報・アラームのためにサーバーとつながっています")
        .setPriority(NotificationCompat.PRIORITY_MIN)
        .setOngoing(true)
        .setShowWhen(false)
        .setContentIntent(
            PendingIntent.getActivity(
                this,
                0,
                Intent(this, MainActivity::class.java).putExtra(MainActivity.EXTRA_OPEN, MainActivity.OPEN_SETTINGS),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            ),
        )
        .build()

    override fun onDestroy() {
        networkCallback?.let { cb -> runCatching { getSystemService(ConnectivityManager::class.java)?.unregisterNetworkCallback(cb) } }
        scope.cancel()
        super.onDestroy()
    }

    companion object {
        private const val ACTION_REFRESH = "moe.kawaiimusic.agentdesk.device.REFRESH"

        /** 1 回のポーリングで待つ秒数（サーバーの上限は 50 秒）。 */
        private const val WAIT_SECONDS = 45

        /** 設定がオンでログイン済みなら始める（動いていれば何もしない）。 */
        fun start(context: Context) = send(context, null)

        /** 申告する機能が変わったので、つなぎ直す。 */
        fun refresh(context: Context) = send(context, ACTION_REFRESH)

        fun stop(context: Context) {
            context.stopService(Intent(context, DeviceLinkService::class.java))
        }

        private fun send(context: Context, action: String?) {
            val app = context.applicationContext as? AgentDeskApplication ?: return
            if (!DeviceSettings(context).linkEnabled || app.container.tokenStore.get() == null) {
                stop(context)
                return
            }
            try {
                ContextCompat.startForegroundService(context, Intent(context, DeviceLinkService::class.java).setAction(action))
            } catch (_: Exception) {
                // Android 12 以降、バックグラウンドからは前景サービスを始められない。次にアプリを開いたときに始まる。
            }
        }
    }
}
