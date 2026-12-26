package moe.kawaiimusic.agentdesk.device

import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow

/**
 * 端末向けイベントの処理（FCM で起こされたとき・アプリを開いたとき）から、開いているチャット画面への合図。
 *
 * お知らせ（リマインド・予定など）はサーバーがチャット履歴にも残すので、届いたらチャット画面が履歴を取り直して出す。
 */
object ChatSignals {
    private val notices = MutableSharedFlow<String>(extraBufferCapacity = 8)

    /** お知らせが届いた Bot の ID。 */
    val noticeArrived: SharedFlow<String> = notices.asSharedFlow()

    fun emitNotice(botId: String) {
        notices.tryEmit(botId)
    }
}
