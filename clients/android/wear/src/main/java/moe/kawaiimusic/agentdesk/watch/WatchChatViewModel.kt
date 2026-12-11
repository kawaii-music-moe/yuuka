package moe.kawaiimusic.agentdesk.watch

import android.app.Application
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.launch
import java.util.UUID

/** 時計の 2 つのモード（[WatchChatMode] の値）。 */
enum class ChatMode(val wire: String) {
    /** 指示を送るだけ。返事はスマホに通知され、スマホで読む。 */
    Notify(WatchChatMode.NOTIFY),

    /** 会話。返事を時計に表示して読み上げ、続けて聞き取る。 */
    Conversation(WatchChatMode.CONVERSATION),
}

sealed interface Phase {
    data object Idle : Phase

    /** スマホへ送っている（サーバーが受け付けるまで）。 */
    data object Sending : Phase

    /** 返事を待っている（会話モード）。 */
    data object Waiting : Phase

    /** 返事を読み上げている（会話モード）。 */
    data object Speaking : Phase

    /** 送り終えた（通知モード）。 */
    data class Sent(val message: String) : Phase

    data class Failed(val message: String) : Phase
}

data class Turn(val fromUser: Boolean, val text: String, val speaker: String? = null)

/**
 * 時計のチャット。音声で聞き取った指示をスマホへ送り（[WearPaths.CHAT_SEND]）、
 * スマホが選択中のエージェントのチャットへ送って返事を待つ。
 */
class WatchChatViewModel(private val app: Application, val mode: ChatMode) : AndroidViewModel(app) {
    var phase by mutableStateOf<Phase>(Phase.Idle)
        private set

    /** この画面で話したこと（会話モードの表示用。スマホのチャットにも同じものが残る）。 */
    val turns = mutableStateListOf<Turn>()

    /** 会話モードで、読み上げのあと続けて聞き取るか。 */
    var autoListen by mutableStateOf(true)

    private val listen = MutableSharedFlow<Unit>(extraBufferCapacity = 1)

    /** 聞き取りを始めてほしい合図（画面が音声入力を開く）。 */
    val listenRequests: SharedFlow<Unit> = listen.asSharedFlow()

    /** 読み上げ。TextToSpeech のバインドは重いので、会話モードで初めて要るときに作る（通知モードでは作らない）。 */
    private var speaker: WatchSpeaker? = null
    private var pendingId: String? = null
    private var watchdog: Job? = null
    private var speaking: Job? = null

    init {
        viewModelScope.launch { WatchBus.chatIncoming.collect(::onIncoming) }
    }

    /** 音声入力の結果。空（取り消し・聞き取れない）なら何もしない。 */
    fun onRecognized(text: String?) {
        val said = text?.trim().orEmpty()
        if (said.isNotEmpty()) submit(said)
    }

    fun onRecognizerMissing() {
        phase = Phase.Failed("この時計では音声入力が使えません。")
    }

    /** 読み上げを止める（聞き取りを始める前など）。 */
    fun stopSpeaking() {
        speaking?.cancel()
        speaker?.stop()
        if (phase == Phase.Speaking) phase = Phase.Idle
    }

    fun submit(text: String) {
        stopSpeaking()
        forgetPending()
        // 返事を待つ間にエンジンの初期化を済ませておく（最初の読み上げが遅れないように）。
        if (mode == ChatMode.Conversation) speakerOrCreate()
        val id = UUID.randomUUID().toString()
        pendingId = id
        WatchBus.awaiting += id
        turns += Turn(fromUser = true, text = text)
        phase = Phase.Sending
        watchdog = viewModelScope.launch {
            val sent = PhoneLink.send(app, WearPaths.CHAT_SEND, encode(WatchChatRequest.serializer(), WatchChatRequest(id, text, mode.wire)))
            if (!sent) {
                fail(id, "スマホにつながりません。スマホの Bluetooth と Yuuka アプリを確認してください。")
                return@launch
            }
            delay(ACCEPT_TIMEOUT_MS)
            fail(id, "スマホから応答がありません。スマホの Yuuka アプリを確認してください。")
        }
    }

    private fun onIncoming(incoming: ChatIncoming) {
        when (incoming) {
            is ChatIncoming.Status -> {
                val status = incoming.status
                if (status.requestId != pendingId) return
                if (status.state != WatchChatStatus.ACCEPTED) {
                    fail(status.requestId, status.failureMessage)
                    return
                }
                watchdog?.cancel()
                when (mode) {
                    ChatMode.Notify -> {
                        // 返事はスマホに通知される（時計にも転送される）。この画面ではもう待たない。
                        forgetPending()
                        phase = Phase.Sent("送りました。返事はスマホに通知します。")
                    }
                    ChatMode.Conversation -> {
                        phase = Phase.Waiting
                        watchdog = viewModelScope.launch {
                            delay(REPLY_TIMEOUT_MS)
                            fail(status.requestId, "時間内に返事が届きませんでした。スマホのチャットで確認してください。")
                        }
                    }
                }
            }
            is ChatIncoming.Reply -> {
                val reply = incoming.reply
                if (reply.requestId != pendingId) return
                forgetPending()
                turns += Turn(fromUser = false, text = reply.text, speaker = reply.agentName)
                phase = Phase.Speaking
                speaking = viewModelScope.launch {
                    speakerOrCreate().speak(reply.speech)
                    phase = Phase.Idle
                    // 画面が見えているときだけ続けて聞き取る（腕を下ろして画面が消えたら会話を終える）。
                    if (autoListen && WatchBus.uiVisible) listen.tryEmit(Unit)
                }
            }
        }
    }

    /** 読み上げを返す。まだ無ければ作る（TextToSpeech をバインドする）。 */
    private fun speakerOrCreate(): WatchSpeaker = speaker ?: WatchSpeaker(app).also { speaker = it }

    private fun fail(requestId: String, message: String) {
        if (requestId != pendingId) return
        forgetPending()
        phase = Phase.Failed(message)
    }

    private fun forgetPending() {
        watchdog?.cancel()
        watchdog = null
        pendingId?.let { WatchBus.awaiting -= it }
        pendingId = null
    }

    override fun onCleared() {
        // 待っている返事は、届いたら通知で出す（WatchListenerService）。
        forgetPending()
        speaker?.shutdown()
        speaker = null
        super.onCleared()
    }

    private companion object {
        /** スマホがサーバーへ送り終えるまで（スマホのアプリが起こされる時間を含む）。 */
        const val ACCEPT_TIMEOUT_MS = 45_000L

        /** スマホが返事を待つ上限（4 分）＋余裕。これを過ぎたらスマホからの失敗の知らせも来ないとみなす。 */
        const val REPLY_TIMEOUT_MS = 270_000L
    }
}
