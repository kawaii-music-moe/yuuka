package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.voice.ChatReplySpeaker
import moe.kawaiimusic.agentdesk.voice.HandsFreeEvent
import moe.kawaiimusic.agentdesk.voice.HandsFreePhase
import moe.kawaiimusic.agentdesk.voice.active
import moe.kawaiimusic.agentdesk.voice.nextHandsFree

/**
 * チャット入力欄のハンズフリーモード（マイクの長押しで入る・clients/pwa/src/components/chat/ChatComposer.vue と同じ動き）。
 * 聞き取り → 送信 → 返事を待つ → 読み上げる → また聞き取り、を止めるまで繰り返す。状態遷移は [nextHandsFree]。
 *
 * @param listen 1 回の発話を聞き取る（無音なら空文字）。
 * @param sendAndWait 送って返事を待つ。返事が届かなかった（失敗・取り消し）ら null。
 */
class ChatHandsFree(
    private val scope: CoroutineScope,
    private val listen: suspend () -> String,
    private val sendAndWait: suspend (String) -> String?,
    private val speaker: ChatReplySpeaker,
    private val onError: (String) -> Unit,
) {
    var phase by mutableStateOf(HandsFreePhase.Idle)
        private set
    val active: Boolean get() = phase.active
    private var job: Job? = null

    private fun dispatch(event: HandsFreeEvent) {
        phase = nextHandsFree(phase, event)
    }

    fun start() {
        if (active) return
        dispatch(HandsFreeEvent.Start)
        job = scope.launch {
            try {
                while (phase == HandsFreePhase.Listening) {
                    val text = listen()
                    if (phase != HandsFreePhase.Listening) return@launch
                    // 無音のまま終わったら止める。
                    dispatch(HandsFreeEvent.Heard(text))
                    if (phase != HandsFreePhase.Sending) return@launch
                    val reply = sendAndWait(text)
                    if (phase != HandsFreePhase.Sending) return@launch
                    if (reply == null) {
                        // 送信や応答待ちに失敗した・取り消した（案内はチャット欄に出る）。
                        dispatch(HandsFreeEvent.Error)
                        return@launch
                    }
                    dispatch(HandsFreeEvent.Replied(speak = true))
                    speaker.speak(reply)
                    if (phase != HandsFreePhase.Speaking) return@launch
                    dispatch(HandsFreeEvent.Spoken)
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                onError(describeVoiceError(e))
                dispatch(HandsFreeEvent.Error)
            }
        }
    }

    /** 読み上げ中なら止めて、次を聞く。 */
    fun skipSpeaking() {
        if (phase == HandsFreePhase.Speaking) speaker.stop()
    }

    /** 止める（止めるボタン・画面を離れたとき）。聞き取り途中の文字は送らない。応答待ちはチャットとして続く。 */
    fun stop(event: HandsFreeEvent = HandsFreeEvent.Stop) {
        if (!active) return
        dispatch(event)
        job?.cancel()
        job = null
        speaker.stop()
    }
}
