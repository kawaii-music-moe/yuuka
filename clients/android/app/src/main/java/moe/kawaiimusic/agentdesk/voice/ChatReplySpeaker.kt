package moe.kawaiimusic.agentdesk.voice

import android.content.Context
import kotlinx.coroutines.CancellationException
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiClient

/**
 * チャット画面のハンズフリーモードで返事を読み上げる仕組み（clients/pwa/src/voice/chatSpeaker.ts の Android 版）。
 * 音声チャット画面と同じ声・速さの設定を使う。サーバーで作れればサーバーで、無理なら端末標準の読み上げにする。
 */
class ChatReplySpeaker(context: Context, gateway: AgentGateway, api: ApiClient) {
    private val appContext = context.applicationContext
    private val prefs = VoicePreferences(appContext)
    private val tts = ServerTts(api)
    private val store = VoiceStore(appContext, gateway)
    private val player = PcmPlayer()
    private var system: SystemSpeaker? = null
    private var chosen: ReplySpeaker? = null
    private var current: ReplySpeaker? = null

    /** 返事を読み上げ、読み終える（または止められる）と戻る。読み上げられなければ何もしない。 */
    suspend fun speak(text: String) {
        val speaker = chosen ?: choose()?.also { chosen = it } ?: return
        current = speaker
        speaker.speak(speechSentences(text))
    }

    fun stop() {
        current?.stop()
    }

    fun shutdown() {
        current?.stop()
        system?.shutdown()
    }

    private suspend fun choose(): ReplySpeaker? {
        if (tts.available()) {
            val spec = agentVoiceSpec() ?: VoiceSpec.Design(DEFAULT_CAPTION, 0)
            return ServerSpeaker(tts, player, { spec }) { prefs.speed }
        }
        val device = system ?: SystemSpeaker(appContext).also { system = it }
        if (!device.available()) return null
        device.durationScale = prefs.speed
        return device
    }

    /** 選択中エージェント（Bot）の声（音声チャット画面と同じ。読めなければ null で、既定の声にする）。 */
    private suspend fun agentVoiceSpec(): VoiceSpec? = try {
        store.loadAgentVoice()?.let {
            VoiceSpec.Clone(it.voice.caption, "bot-voice-${it.voice.id}-${it.voice.createdAt}", it.speaker)
        }
    } catch (e: CancellationException) {
        throw e
    } catch (_: Exception) {
        null
    }
}
