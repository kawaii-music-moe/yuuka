package moe.kawaiimusic.agentdesk.wear

import android.content.Context
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.Wearable
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.tasks.await
import moe.kawaiimusic.agentdesk.AppContainer
import moe.kawaiimusic.agentdesk.alarm.Alarm
import moe.kawaiimusic.agentdesk.util.attempt
import moe.kawaiimusic.agentdesk.util.ignoringFailure

/**
 * スマホから時計へメッセージを送る。時計が無い・Google Play 開発者サービスが無い端末では何もしない
 * （時計との連携はおまけなので、失敗してもスマホ側の動作は変えない）。
 */
object WatchLink {
    /** 特定の時計（メッセージをくれた時計）へ送る。届けられたら true。 */
    suspend fun send(context: Context, nodeId: String, path: String, data: ByteArray): Boolean =
        attempt(onFailure = { false }) {
            Wearable.getMessageClient(context.applicationContext).sendMessage(nodeId, path, data).await()
            true
        }

    /** 時計からの指示を受け付けた・失敗したことを、その時計へ伝える。 */
    suspend fun chatStatus(context: Context, nodeId: String, status: WatchChatStatus): Boolean =
        send(context, nodeId, WearPaths.CHAT_STATUS, WearCodec.encode(WatchChatStatus.serializer(), status))

    /** つながっている時計（時計アプリが入っているもの）すべてへ、結果を待たずに送る。 */
    fun broadcast(context: Context, path: String, data: ByteArray) {
        val app = context.applicationContext
        runCatching {
            Wearable.getCapabilityClient(app)
                .getCapability(CAPABILITY_WATCH, CapabilityClient.FILTER_REACHABLE)
                .addOnSuccessListener { info ->
                    val messages = Wearable.getMessageClient(app)
                    info.nodes.forEach { node -> messages.sendMessage(node.id, path, data) }
                }
        }
    }

    /** 選択中のエージェントが変わるたびに、つながっている時計へ知らせる（プロセスが動いている間ずっと）。 */
    fun followAgent(context: Context, container: AppContainer) {
        val app = context.applicationContext
        CoroutineScope(SupervisorJob() + Dispatchers.IO).launch {
            announceAgentChanges(
                container.agentStore.current,
                status = { agent ->
                    if (container.tokenStore.get() == null) {
                        PhoneStatus(loggedIn = false)
                    } else {
                        // 選んだものが一覧に無いときは、名前が分からないだけなので「選ばれていない」とは伝えない。
                        val unknown = agent == null && container.agentStore.selectedId.isNotEmpty()
                        PhoneStatus(loggedIn = true, agentName = agent?.name, agentUnknown = if (unknown) true else null)
                    }
                },
                send = { sendToAll(app, WearPaths.STATUS, WearCodec.encode(PhoneStatus.serializer(), it)) },
            )
        }
    }

    /** つながっている時計すべてへ、順に送り終えるまで待つ（続けて送るものが入れ替わらないように）。 */
    private suspend fun sendToAll(context: Context, path: String, data: ByteArray) {
        ignoringFailure {
            Wearable.getCapabilityClient(context)
                .getCapability(CAPABILITY_WATCH, CapabilityClient.FILTER_REACHABLE).await()
                .nodes.forEach { send(context, it.id, path, data) }
        }
    }

    /** アラームが鳴り始めた（時計も振動させ、時計から止められるようにする）。 */
    fun alarmRinging(context: Context, alarm: Alarm) {
        val payload = WatchAlarm(
            id = alarm.id,
            time = alarm.timeText,
            label = alarm.label,
            vibrate = alarm.vibrate,
            snoozeMinutes = alarm.snoozeMinutes,
        )
        broadcast(context, WearPaths.ALARM_RING, WearCodec.encode(WatchAlarm.serializer(), payload))
    }

    /** アラームが止まった（時計の振動と画面を閉じる）。 */
    fun alarmStopped(context: Context, id: Long) {
        broadcast(context, WearPaths.ALARM_STOPPED, WearCodec.encode(WatchAlarmRef.serializer(), WatchAlarmRef(id)))
    }
}
