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
            val spec = savedVoiceSpec() ?: VoiceSpec.Design(prefs.caption.trim().ifEmpty { DEFAULT_CAPTION }, prefs.voiceSeed)
            return ServerSpeaker(tts, player, { spec }) { prefs.speed }
        }
        val device = system ?: SystemSpeaker(appContext).also { system = it }
        if (!device.available()) return null
        device.durationScale = prefs.speed
        return device
    }

    /** 音声チャット画面で選んでいる保存した声（読めなければ null で、特徴から作る声にする）。 */
    private suspend fun savedVoiceSpec(): VoiceSpec? = try {
        val saved = store.list().firstOrNull { it.id == prefs.selectedVoice }?.takeIf { usable(it) }
        saved?.let { VoiceSpec.Clone(it.caption, "${it.id}-${it.createdAt}", store.loadSpeaker(it)) }
    } catch (e: CancellationException) {
        throw e
    } catch (_: Exception) {
        null
    }
}
