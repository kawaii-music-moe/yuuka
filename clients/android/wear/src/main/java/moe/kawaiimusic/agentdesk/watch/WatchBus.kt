package moe.kawaiimusic.agentdesk.watch

import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.Collections

/** スマホから届いたチャットの知らせ。 */
sealed interface ChatIncoming {
    data class Status(val status: WatchChatStatus) : ChatIncoming
    data class Reply(val reply: WatchChatReply) : ChatIncoming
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

    /** 画面が返事を待っている指示の `requestId`。ここに無い返事は（画面が閉じられたので）通知で出す。 */
    val awaiting: MutableSet<String> = Collections.synchronizedSet(mutableSetOf())

    /** アプリの画面が見えているか（会話モードで、読み上げのあと続けて聞き取るかの判断に使う）。 */
    @Volatile
    var uiVisible = false

    fun emit(incoming: ChatIncoming) {
        chat.tryEmit(incoming)
    }

    fun setPhone(status: PhoneStatus) {
        _phone.value = status
    }
}
