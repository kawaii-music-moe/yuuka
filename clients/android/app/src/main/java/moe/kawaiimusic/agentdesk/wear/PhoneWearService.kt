package moe.kawaiimusic.agentdesk.wear

import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.WearableListenerService
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import moe.kawaiimusic.agentdesk.alarm.AlarmRingService
import moe.kawaiimusic.agentdesk.appContainer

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
                WatchChatWorker.enqueue(this, event.sourceNodeId, request.copy(text = request.text.trim().take(MAX_INPUT_CHARS)))
            }
            WearPaths.ALARM_DISMISS -> onAlarmAction(event) { AlarmRingService.dismiss(this) }
            WearPaths.ALARM_SNOOZE -> onAlarmAction(event) { id -> AlarmRingService.snooze(this, id) }
            WearPaths.STATUS_REQUEST -> runBlocking {
                withTimeoutOrNull(STATUS_BUDGET_MS) {
                    val status = currentStatus()
                    WatchLink.send(this@PhoneWearService, event.sourceNodeId, WearPaths.STATUS, WearCodec.encode(PhoneStatus.serializer(), status))
                }
            }
        }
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
        store.refreshIfUnknown(container.api)
        return PhoneStatus(loggedIn = true, agentName = store.selected?.name)
    }

    private companion object {
        /** チャットの入力欄と同じくらいの上限（音声入力でこれを超えることはまず無い）。 */
        const val MAX_INPUT_CHARS = 4_000
        const val STATUS_BUDGET_MS = 8_000L
    }
}
