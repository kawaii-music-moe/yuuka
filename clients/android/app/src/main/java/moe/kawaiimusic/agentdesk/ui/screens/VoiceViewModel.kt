package moe.kawaiimusic.agentdesk.ui.screens

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiClient
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatReplyTimeoutException
import moe.kawaiimusic.agentdesk.voice.AgentVoice
import moe.kawaiimusic.agentdesk.voice.DEFAULT_CAPTION
import moe.kawaiimusic.agentdesk.voice.EngineStatus
import moe.kawaiimusic.agentdesk.voice.PcmPlayer
import moe.kawaiimusic.agentdesk.voice.ReplySpeaker
import moe.kawaiimusic.agentdesk.voice.ServerSpeaker
import moe.kawaiimusic.agentdesk.voice.ServerTts
import moe.kawaiimusic.agentdesk.voice.SpeechInput
import moe.kawaiimusic.agentdesk.voice.SpeechStats
import moe.kawaiimusic.agentdesk.voice.SystemSpeaker
import moe.kawaiimusic.agentdesk.voice.VoicePreferences
import moe.kawaiimusic.agentdesk.voice.VoiceSpec
import moe.kawaiimusic.agentdesk.voice.VoiceStore
import moe.kawaiimusic.agentdesk.voice.speechSentences

/** 会話の段階。 */
enum class VoicePhase { Idle, Listening, Thinking, Speaking }

private const val PREVIEW_TEXT = "こんにちは。この声で読み上げますね。"

/** 送信・応答待ち・音声入力・読み上げの失敗を、画面に出す案内文にする（clients/pwa/src/utils/chatReply.ts の detail 版）。 */
fun describeVoiceError(cause: Throwable): String = when {
    cause is ApiException && cause.serverMessage != null && cause.status in setOf(400, 409, 429) -> cause.serverMessage
    cause is ChatReplyTimeoutException -> "エージェントの応答を待ちきれませんでした。チャット画面で履歴を確認してください。"
    cause is ApiException && cause.status == 401 -> "ログインの有効期限が切れました。ログインし直してください。"
    !cause.message.isNullOrEmpty() && cause !is ApiException -> cause.message!!
    else -> "メッセージを送信できませんでした。"
}

/**
 * チャットを音声だけで使う画面（clients/pwa/src/pages/VoicePage.vue）のロジック。話す → 送信 → 返答を読み上げる、を
 * 1 往復とし、ハンズフリーなら読み終えたら次の発話を聞き始める。チャットの履歴はチャット画面と共通。
 * 読み上げはサーバーの Irodori-TTS（使えなければ端末標準の読み上げ）。
 * 声はエージェント（Bot）ごとに管理画面で作って選ぶ（アプリでは作らない）。
 */
class VoiceViewModel(context: Context, private val gateway: AgentGateway, api: ApiClient) : ViewModel() {
    private val appContext = context.applicationContext
    private val prefs = VoicePreferences(appContext)
    private val tts = ServerTts(api)
    private val store = VoiceStore(appContext, gateway)
    private val player = PcmPlayer()
    private val deviceSpeaker = SystemSpeaker(appContext)
    private val serverSpeaker = ServerSpeaker(tts, player, ::voiceSpec) { speed }
    private val speech = SpeechInput(appContext)

    /** 音声入力が使えるか（使えなければ文字で送る）。 */
    val canListen: Boolean = speech.available()

    // この端末に保存する設定
    var handsFree by mutableStateOf(prefs.handsFree)
        private set
    var speed by mutableStateOf(prefs.speed)
        private set

    // 会話
    var engine by mutableStateOf<EngineStatus>(EngineStatus.Checking)
        private set
    var phase by mutableStateOf(VoicePhase.Idle)
        private set
    var heard by mutableStateOf("")
        private set
    var reply by mutableStateOf<ChatMessage?>(null)
        private set
    var typed by mutableStateOf("")
    var error by mutableStateOf("")
        private set
    var slow by mutableStateOf(false)
        private set
    var stats by mutableStateOf<SpeechStats?>(null)
        private set

    // 声（エージェントごと。管理画面の Bot設定 › 声 で作って選ぶ）
    var agentVoice by mutableStateOf<AgentVoice?>(null)
        private set
    var voiceError by mutableStateOf("")
        private set
    var previewing by mutableStateOf(false)
        private set

    private var speaker: ReplySpeaker? = null

    /** 声で読めるか（Irodori・端末標準のどちらでも）。 */
    val canPreview: Boolean get() = engine.usesIrodoriOrDevice && !previewing && phase == VoicePhase.Idle

    private val EngineStatus.usesIrodoriOrDevice get() = this == EngineStatus.Server || this is EngineStatus.Device

    init {
        viewModelScope.launch {
            engine = when {
                tts.available() -> EngineStatus.Server
                deviceSpeaker.available() -> EngineStatus.Device("サーバーでの音声生成が設定されていません")
                else -> EngineStatus.None("端末に読み上げの機能がありません")
            }
            if (engine == EngineStatus.Server) loadAgentVoice()
        }
    }

    /** 今の声。エージェントに声が選ばれていなければ（読み込めなければ）、特徴から作る既定の声にする。 */
    private fun voiceSpec(): VoiceSpec {
        val current = agentVoice ?: return VoiceSpec.Design(DEFAULT_CAPTION, 0)
        // key はサーバーでの生成が話者条件を覚えておくため（同じ声なら毎回送らない）。
        return VoiceSpec.Clone(current.voice.caption, "bot-voice-${current.voice.id}-${current.voice.createdAt}", current.speaker)
    }

    /** 選択中エージェントの声を読み込む（端末のキャッシュか、無ければサーバーから）。 */
    private suspend fun loadAgentVoice() {
        voiceError = ""
        agentVoice = try {
            store.loadAgentVoice()
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            voiceError = e.message?.let { "エージェントの声を読み込めませんでした（既定の声で読みます）: $it" }
                ?: "エージェントの声を読み込めませんでした（既定の声で読みます）。"
            null
        }
    }

    private fun currentSpeaker(): ReplySpeaker? = when (engine) {
        EngineStatus.Server -> serverSpeaker
        is EngineStatus.Device -> deviceSpeaker.also { it.durationScale = speed }
        else -> null
    }

    /** 聞き取った（入力した）文を送り、返答を読み上げる。 */
    private suspend fun exchange(text: String) {
        heard = text
        reply = null
        phase = VoicePhase.Thinking
        slow = false
        val message = gateway.sendChatMessage(text, emptyList(), onTick = { _, elapsedMs -> slow = elapsedMs >= SLOW_HINT_AFTER_MS })
        reply = message
        val current = currentSpeaker()
        if (current == null) {
            phase = VoicePhase.Idle
            return
        }
        speaker = current
        phase = VoicePhase.Speaking
        current.speak(speechSentences(message.content))?.let { stats = it }
    }

    /** 1 往復（聞く → 送る → 読み上げる）。ハンズフリーなら続けて次を聞く。 */
    private fun turn() {
        error = ""
        viewModelScope.launch {
            try {
                while (true) {
                    phase = VoicePhase.Listening
                    heard = ""
                    val text = speech.listenOnce { heard = it }
                    if (phase != VoicePhase.Listening) return@launch
                    if (text.isBlank()) {
                        phase = VoicePhase.Idle
                        return@launch
                    }
                    exchange(text)
                    // 読み上げ中に止められた（別の往復が始まった）ら、この往復はここで終える。
                    if (phase != VoicePhase.Speaking) return@launch
                    phase = VoicePhase.Idle
                    if (!handsFree) return@launch
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = describeVoiceError(e)
                phase = VoicePhase.Idle
            }
        }
    }

    /** マイクのボタン（RECORD_AUDIO を許可済みのときに呼ぶ）。 */
    fun onMic() {
        when (phase) {
            VoicePhase.Listening -> speech.finish()
            VoicePhase.Thinking -> Unit
            VoicePhase.Speaking -> {
                speaker?.stop()
                phase = VoicePhase.Idle
                if (canListen) turn()
            }
            VoicePhase.Idle -> if (canListen) turn()
        }
    }

    fun sendTyped() {
        val text = typed.trim()
        if (text.isEmpty() || phase == VoicePhase.Thinking || phase == VoicePhase.Listening) return
        speaker?.stop()
        typed = ""
        error = ""
        viewModelScope.launch {
            try {
                exchange(text)
                if (phase == VoicePhase.Speaking) phase = VoicePhase.Idle
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = describeVoiceError(e)
                phase = VoicePhase.Idle
            }
        }
    }

    /** 画面を離れたら、聞き取り・読み上げを止める。 */
    fun pause() {
        speech.finish()
        speaker?.stop()
        if (phase != VoicePhase.Thinking) phase = VoicePhase.Idle
    }

    fun updateHandsFree(value: Boolean) {
        handsFree = value
        prefs.handsFree = value
    }

    fun updateSpeed(value: Double) {
        speed = value
        prefs.speed = value
    }

    /** 今の声で短い文を読む。 */
    fun preview() {
        if (phase != VoicePhase.Idle || previewing) return
        previewing = true
        error = ""
        viewModelScope.launch {
            try {
                val current = currentSpeaker()
                speaker = current
                current?.speak(listOf(PREVIEW_TEXT))
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                error = describeVoiceError(e)
            } finally {
                previewing = false
            }
        }
    }

    override fun onCleared() {
        speaker?.stop()
        serverSpeaker.stop()
        deviceSpeaker.stop()
        deviceSpeaker.shutdown()
        super.onCleared()
    }
}
