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
import moe.kawaiimusic.agentdesk.wear.WatchChatMode
import moe.kawaiimusic.agentdesk.wear.WatchChatReply
import moe.kawaiimusic.agentdesk.wear.WatchChatRequest
import moe.kawaiimusic.agentdesk.wear.WatchChatStatus
import moe.kawaiimusic.agentdesk.wear.WearCodec
import moe.kawaiimusic.agentdesk.wear.WearPaths
import java.util.UUID

/**
 * 時計のチャット。音声で聞き取った指示をスマホへ送り（[WearPaths.CHAT_SEND]）、
 * スマホが選択中のエージェントのチャットへ送って返事を待つ。返事は時計に表示し、
 * [WatchSettings.readAloud] がオンなら読み上げる。
 */
class WatchChatViewModel(private val app: Application) : AndroidViewModel(app) {
    var phase by mutableStateOf<Phase>(Phase.Idle)
        private set

    private val _turns = mutableStateListOf<Turn>()

    /** この画面で話したこと（スマホのチャットにも同じものが残る）。 */
    val turns: List<Turn> get() = _turns

    /** 読み上げのあと、続けて聞き取るか。 */
    var autoListen by mutableStateOf(true)
        private set

    private val listen = MutableSharedFlow<Unit>(extraBufferCapacity = 1)

    /** 聞き取りを始めてほしい合図（画面が音声入力を開く）。 */
    val listenRequests: SharedFlow<Unit> = listen.asSharedFlow()

    /** 読み上げ。TextToSpeech のバインドは重いので、初めて要るときに作る（読み上げがオフなら作らない）。 */
    private var speaker: WatchSpeaker? = null

    /** 応答を待っている指示の `requestId`。 */
    private var pendingId: String? = null

    /** 応答が来ないまま時間切れになったら失敗にする。 */
    private var watchdog: Job? = null
    private var speaking: Job? = null

    init {
        viewModelScope.launch { WatchBus.chatIncoming.collect(::onIncoming) }
        // 読み上げの途中でオフにしたら、すぐ止める。
        viewModelScope.launch { WatchSettings.readAloud.collect { on -> if (!on) stopSpeaking() } }
    }

    /** 音声入力の結果。空（取り消し・聞き取れない）なら何もしない。 */
    fun onRecognized(text: String?) {
        val said = text?.trim().orEmpty()
        if (said.isNotEmpty()) submit(said)
    }

    fun onRecognizerMissing() {
        phase = Phase.Failed("この時計では音声入力が使えません。")
    }

    fun toggleAutoListen() {
        autoListen = !autoListen
    }

    /** 読み上げを止める（聞き取りを始める前など）。 */
    fun stopSpeaking() {
        speaking?.cancel()
        speaker?.stop()
        if (phase == Phase.Speaking) phase = Phase.Idle
    }

    private fun submit(text: String) {
        stopSpeaking()
        forgetPending()
        // 返事を待つ間にエンジンの初期化を済ませておく（最初の読み上げが遅れないように）。
        if (WatchSettings.readAloud.value) speakerOrCreate()
        val request = WatchChatRequest(UUID.randomUUID().toString(), text, WatchChatMode.CONVERSATION)
        pendingId = request.requestId
        WatchBus.startAwaiting(request.requestId)
        _turns += Turn(fromUser = true, text = text)
        phase = Phase.Sending
        watchdog = viewModelScope.launch {
            if (!PhoneLink.send(app, WearPaths.CHAT_SEND, WearCodec.encode(WatchChatRequest.serializer(), request))) {
                fail(request.requestId, "スマホにつながりません。スマホの Bluetooth と Yuuka アプリを確認してください。")
                return@launch
            }
            delay(ACCEPT_TIMEOUT_MS)
            fail(request.requestId, "スマホから応答がありません。スマホの Yuuka アプリを確認してください。")
        }
    }

    private fun onIncoming(incoming: ChatIncoming) {
        // 待つのをやめた指示への遅れた知らせは捨てる。
        if (incoming.requestId != pendingId) return
        when (incoming) {
            is ChatIncoming.Status -> onStatus(incoming.status)
            is ChatIncoming.Reply -> onReply(incoming.reply)
        }
    }

    private fun onStatus(status: WatchChatStatus) {
        if (status.state != WatchChatStatus.ACCEPTED) {
            fail(status.requestId, status.failureMessage)
            return
        }
        phase = Phase.Waiting
        watchdog?.cancel()
        watchdog = viewModelScope.launch {
            delay(REPLY_TIMEOUT_MS)
            fail(status.requestId, "時間内に返事が届きませんでした。スマホのチャットで確認してください。")
        }
    }

    private fun onReply(reply: WatchChatReply) {
        forgetPending()
        _turns += Turn(fromUser = false, text = reply.text, speaker = reply.agentName)
        if (!WatchSettings.readAloud.value) {
            phase = Phase.Idle
            // 声で知らせないので、画面が消えていたら通知で気づけるようにする。
            if (!WatchBus.uiVisible) WatchNotifications.reply(app, reply)
            return
        }
        phase = Phase.Speaking
        speaking = viewModelScope.launch {
            speakerOrCreate().speak(reply.speech)
            phase = Phase.Idle
            // 画面が見えているときだけ続けて聞き取る（腕を下ろして画面が消えたら会話を終える）。
            if (autoListen && WatchBus.uiVisible) listen.tryEmit(Unit)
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
        pendingId?.let(WatchBus::stopAwaiting)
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
