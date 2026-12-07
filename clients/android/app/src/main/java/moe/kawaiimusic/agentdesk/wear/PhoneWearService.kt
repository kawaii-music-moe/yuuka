package moe.kawaiimusic.agentdesk.wear

import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.WearableListenerService
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull
import moe.kawaiimusic.agentdesk.AgentDeskApplication
import moe.kawaiimusic.agentdesk.alarm.AlarmRingService

/**
 * 時計（clients/android/wear）からのメッセージを受ける。アプリが動いていなくても Google Play 開発者サービスが起こす。
 *
 * - 音声の指示 → [WatchChatWorker] でチャットへ送り、返事を待つ
 * - アラームの停止・スヌーズ → 鳴っているアラームに対して行う
 * - 状態の問い合わせ → ログイン状態と選択中のエージェント名を返す
 */
class PhoneWearService : WearableListenerService() {
    private val container get() = (application as AgentDeskApplication).container

    override fun onMessageReceived(event: MessageEvent) {
        when (event.path) {
            WearPaths.CHAT_SEND -> {
                val request = WatchLink.decode(WatchChatRequest.serializer(), event.data) ?: return
                if (request.text.isBlank()) return
                WatchChatWorker.enqueue(this, event.sourceNodeId, request.copy(text = request.text.trim().take(MAX_INPUT_CHARS)))
            }
            WearPaths.ALARM_DISMISS -> {
                val ref = WatchLink.decode(WatchAlarmRef.serializer(), event.data) ?: return
                if (AlarmRingService.ringing.value?.id == ref.id) {
                    // 鳴っている間は前景サービスが動いているので、バックグラウンドからでもサービスへ届けられる。
                    runCatching { AlarmRingService.dismiss(this) }
                } else {
                    // もう止まっている（スマホで止めた等）。時計の画面を閉じさせる。
                    WatchLink.alarmStopped(this, ref.id)
                }
            }
            WearPaths.ALARM_SNOOZE -> {
                val ref = WatchLink.decode(WatchAlarmRef.serializer(), event.data) ?: return
                if (AlarmRingService.ringing.value?.id == ref.id) {
                    runCatching { AlarmRingService.snooze(this, ref.id) }
                } else {
                    WatchLink.alarmStopped(this, ref.id)
                }
            }
            WearPaths.STATUS_REQUEST -> runBlocking {
                withTimeoutOrNull(STATUS_BUDGET_MS) {
                    val status = currentStatus()
                    WatchLink.send(this@PhoneWearService, event.sourceNodeId, WearPaths.STATUS, WatchLink.encode(PhoneStatus.serializer(), status))
                }
            }
        }
    }

    private suspend fun currentStatus(): PhoneStatus {
        if (container.tokenStore.get() == null) return PhoneStatus(loggedIn = false)
        val store = container.agentStore
        if (store.selected == null) {
            try {
                store.refresh(container.api)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
            }
        }
        return PhoneStatus(loggedIn = true, agentName = store.selected?.name)
    }

    private companion object {
        /** チャットの入力欄と同じくらいの上限（音声入力でこれを超えることはまず無い）。 */
        const val MAX_INPUT_CHARS = 4_000
        const val STATUS_BUDGET_MS = 8_000L
    }
}
