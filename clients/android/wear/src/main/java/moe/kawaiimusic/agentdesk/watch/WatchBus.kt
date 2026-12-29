package moe.kawaiimusic.agentdesk.watch

import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import moe.kawaiimusic.agentdesk.wear.PhoneStatus
import moe.kawaiimusic.agentdesk.wear.WatchChatReply
import moe.kawaiimusic.agentdesk.wear.WatchChatRequest
import moe.kawaiimusic.agentdesk.wear.WatchChatStatus
import java.util.Collections

/** スマホから届いたチャットの知らせ。 */
sealed interface ChatIncoming {
    /** どの指示への知らせか（[WatchChatRequest.requestId]）。 */
    val requestId: String

    data class Status(val status: WatchChatStatus) : ChatIncoming {
        override val requestId: String get() = status.requestId
    }

    data class Reply(val reply: WatchChatReply) : ChatIncoming {
        override val requestId: String get() = reply.requestId
    }
}

/** 送れなかった知らせに出す文（スマホが理由を付けていなければ決まった文）。 */
internal val WatchChatStatus.failureMessage: String
    get() = message ?: "送れませんでした。"

/**
 * [WatchListenerService]（メッセージの受け口）から画面への受け渡し（同じプロセスの中だけ）。
 */
object WatchBus {
    private val chat = MutableSharedFlow<ChatIncoming>(extraBufferCapacity = 16)
    val chatIncoming: SharedFlow<ChatIncoming> = chat.asSharedFlow()

    private val _phone = MutableStateFlow<PhoneStatus?>(null)

    /** スマホのアプリの状態（問い合わせに返ってきたもの。まだなら null）。 */
    val phone: StateFlow<PhoneStatus?> = _phone.asStateFlow()

    /** 画面が返事を待っている指示の `requestId`。 */
    private val awaiting: MutableSet<String> = Collections.synchronizedSet(mutableSetOf())

    /** アプリの画面が見えているか（返事を通知でも知らせるか、読み上げのあと続けて聞き取るかの判断に使う）。 */
    @Volatile
    var uiVisible = false

    /** 画面が `requestId` への知らせを待ち始めた。 */
    fun startAwaiting(requestId: String) {
        awaiting += requestId
    }

    /** 画面が待つのをやめた（受け取った・失敗した・閉じられた）。 */
    fun stopAwaiting(requestId: String) {
        awaiting -= requestId
    }

    /** 待っている画面へ渡す。待っている画面が無ければ（閉じられたので）渡さずに false。 */
    fun deliver(incoming: ChatIncoming): Boolean {
        if (incoming.requestId !in awaiting) return false
        chat.tryEmit(incoming)
        return true
    }

    fun setPhone(status: PhoneStatus) {
        _phone.value = status
    }

    /** 問い合わせ直す前に、前の返事を忘れる（確認中の表示から始める）。 */
    fun forgetPhone() {
        _phone.value = null
    }
}
