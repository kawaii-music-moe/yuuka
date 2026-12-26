package moe.kawaiimusic.agentdesk.wear

import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.WearableListenerService
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.dropWhile
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import moe.kawaiimusic.agentdesk.alarm.AlarmRingService
import moe.kawaiimusic.agentdesk.appContainer
import moe.kawaiimusic.agentdesk.data.Agent
import moe.kawaiimusic.agentdesk.util.ignoringFailure

/**
 * 時計（clients/android/wear）からのメッセージを受ける。アプリが動いていなくても Google Play 開発者サービスが起こす。
 *
 * - 音声の指示 → [WatchChatWorker] でチャットへ送り、返事を待つ
 * - アラームの停止・スヌーズ → 鳴っているアラームに対して行う
 * - 状態の問い合わせ → ログイン状態と選択中のエージェント名を返す
 */
class PhoneWearService : WearableListenerService() {
    private val container get() = appContainer

    override fun onMessageReceived(event: MessageEvent) {
        when (event.path) {
            WearPaths.CHAT_SEND -> {
                val request = WearCodec.decode(WatchChatRequest.serializer(), event.data) ?: return
                if (request.text.isBlank()) return
                if (!WatchChatWorker.enqueue(this, event.sourceNodeId, request.copy(text = request.text.trim()))) {
                    val status = WatchChatStatus(request.requestId, WatchChatStatus.ERROR, "指示が長すぎます。短く分けて話してください。")
                    answer { WatchLink.chatStatus(this, event.sourceNodeId, status) }
                }
            }
            WearPaths.ALARM_DISMISS -> onAlarmAction(event) { AlarmRingService.dismiss(this) }
            WearPaths.ALARM_SNOOZE -> onAlarmAction(event) { id -> AlarmRingService.snooze(this, id) }
            WearPaths.STATUS_REQUEST -> answer {
                WatchLink.send(this, event.sourceNodeId, WearPaths.STATUS, WearCodec.encode(PhoneStatus.serializer(), currentStatus()))
            }
        }
    }

    /** 時計へ返し終えるまで待つ（先に戻ると、送る前にプロセスが止められることがある）。長引いたら諦めて次のメッセージへ進む。 */
    private fun answer(send: suspend () -> Unit) {
        runBlocking { withTimeoutOrNull(ANSWER_BUDGET_MS) { send() } }
    }

    /** 時計で押された停止・スヌーズ。鳴っていれば [action]（引数はアラームの ID）を行う。 */
    private fun onAlarmAction(event: MessageEvent, action: (Long) -> Unit) {
        val id = WearCodec.decode(WatchAlarmRef.serializer(), event.data)?.id ?: return
        if (AlarmRingService.ringing.value?.id == id) {
            // 鳴っている間は前景サービスが動いているので、バックグラウンドからでもサービスへ届けられる。
            runCatching { action(id) }
        } else {
            // もう止まっている（スマホで止めた等）。時計の画面を閉じさせる。
            WatchLink.alarmStopped(this, id)
        }
    }

    private suspend fun currentStatus(): PhoneStatus {
        if (container.tokenStore.get() == null) return PhoneStatus(loggedIn = false)
        val store = container.agentStore
        return agentStatus({ store.selected?.name }) { store.refresh(container.api) }
    }

    private companion object {
        /** 時計へ返すまでに使う時間（状態を調べる [AGENT_WAIT_MS] と、送る時間）。 */
        const val ANSWER_BUDGET_MS = 8_000L
    }
}

/** 状態を返す前に、エージェントの一覧を待つ時間。 */
private const val AGENT_WAIT_MS = 6_000L

/**
 * ログイン済みのときの状態。選択中のエージェントの名前がまだ分からなければ、一覧を取り直してから答える。
 * 取り直しが失敗しても長引いても必ず答える（答えないと、時計は確認中の表示のままになる）。
 */
internal suspend fun agentStatus(selectedName: () -> String?, refresh: suspend () -> Unit): PhoneStatus {
    val known = selectedName() != null || withTimeoutOrNull(AGENT_WAIT_MS) { ignoringFailure { refresh() } } != null
    return PhoneStatus(loggedIn = true, agentName = selectedName(), agentUnknown = if (known) null else true)
}

/**
 * 選択中のエージェントが変わるたびに [send] へ渡す（スマホで切り替えたら、時計の表示もすぐ変わるように）。
 * 起動した直後の「まだ分からない」は知らせない（時計が覚えている名前を消さないため）。
 */
internal suspend fun announceAgentChanges(current: Flow<Agent?>, status: suspend (Agent?) -> PhoneStatus, send: suspend (PhoneStatus) -> Unit) {
    current.dropWhile { it == null }.collect { send(status(it)) }
}
