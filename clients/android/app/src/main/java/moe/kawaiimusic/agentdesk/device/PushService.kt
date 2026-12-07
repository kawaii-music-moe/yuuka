package moe.kawaiimusic.agentdesk.device

import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeoutOrNull

/**
 * FCM の受信。サーバーがイベントを積むと、中身の無い高優先度のメッセージ（`kind=wake`）で起こされるので、
 * そのときにイベントを読んで処理する（[DeviceEventProcessor]）。通知の本文やコマンドは FCM を通らない。
 */
class PushService : FirebaseMessagingService() {
    override fun onNewToken(token: String) {
        PushRegistration.refresh(this)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        if (message.data["kind"] != KIND_WAKE) return
        // このメソッドは専用のスレッドで呼ばれ、終わるまでの短い間だけ動ける。位置情報の取得などのコマンドも
        // ここで済ませる（間に合わなければ、エージェント側は時間切れとして扱う）。
        runBlocking {
            withTimeoutOrNull(WAKE_BUDGET_MS) {
                runCatching { DeviceEventProcessor(applicationContext).fetchAndHandle() }
            }
        }
    }

    private companion object {
        const val KIND_WAKE = "wake"

        /** 起こされてから処理に使う時間（高優先度のメッセージで動ける間に収める）。 */
        const val WAKE_BUDGET_MS = 18_000L
    }
}
