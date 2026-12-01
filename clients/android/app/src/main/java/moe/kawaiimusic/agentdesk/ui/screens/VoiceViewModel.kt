package moe.kawaiimusic.agentdesk.ui.screens

import android.content.Context
import android.net.Uri
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiClient
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatReplyTimeoutException
import moe.kawaiimusic.agentdesk.data.Voice
import moe.kawaiimusic.agentdesk.data.VoicePatch
import moe.kawaiimusic.agentdesk.voice.DEFAULT_CAPTION
import moe.kawaiimusic.agentdesk.voice.DESIGNED_VOICE
import moe.kawaiimusic.agentdesk.voice.EngineStatus
import moe.kawaiimusic.agentdesk.voice.MAX_RECORDING_SECONDS
import moe.kawaiimusic.agentdesk.voice.MIN_SAMPLE_SECONDS
import moe.kawaiimusic.agentdesk.voice.PcmPlayer
import moe.kawaiimusic.agentdesk.voice.REFERENCE_SAMPLE_RATE
import moe.kawaiimusic.agentdesk.voice.Recording
import moe.kawaiimusic.agentdesk.voice.ReplySpeaker
import moe.kawaiimusic.agentdesk.voice.ServerSpeaker
import moe.kawaiimusic.agentdesk.voice.ServerTts
import moe.kawaiimusic.agentdesk.voice.SpeakerCondition
import moe.kawaiimusic.agentdesk.voice.SpeechInput
import moe.kawaiimusic.agentdesk.voice.SpeechStats
import moe.kawaiimusic.agentdesk.voice.SystemSpeaker
import moe.kawaiimusic.agentdesk.voice.VoicePreferences
import moe.kawaiimusic.agentdesk.voice.VoiceSample
import moe.kawaiimusic.agentdesk.voice.VoiceSpec
import moe.kawaiimusic.agentdesk.voice.VoiceStore
import moe.kawaiimusic.agentdesk.voice.decodeSample
import moe.kawaiimusic.agentdesk.voice.speechSentences
import moe.kawaiimusic.agentdesk.voice.usable
import kotlin.math.roundToInt

/** 会話の段階。 */
enum class VoicePhase { Idle, Listening, Thinking, Speaking }

/** 声を作るモーダルのタブ。 */
enum class CreateMode { Design, Sample }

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
 */
class VoiceViewModel(context: Context, private val gateway: AgentGateway, api: ApiClient) : ViewModel() {
    private val appContext = context.applicationContext
    private val prefs = VoicePreferences(appContext)
    private val tts = ServerTts(api)
    private val store = VoiceStore(appContext, gateway)
    private val player = PcmPlayer()
    private val samplePlayer = PcmPlayer()
    private val deviceSpeaker = SystemSpeaker(appContext)
    private val serverSpeaker = ServerSpeaker(tts, player, ::voiceSpec) { speed }
    private val speech = SpeechInput(appContext)

    /** 音声入力が使えるか（使えなければ文字で送る）。 */
    val canListen: Boolean = speech.available()

    // この端末に保存する設定
    var caption by mutableStateOf(prefs.caption)
        private set
    var handsFree by mutableStateOf(prefs.handsFree)
        private set
    var voiceSeed by mutableIntStateOf(prefs.voiceSeed)
        private set
    var selectedVoice by mutableStateOf(prefs.selectedVoice)
        private set
    var speed by mutableStateOf(prefs.speed)
        private set

    /** 特徴から作る声のキャプション（空なら既定の声）。 */
    val designCaption: String get() = caption.trim().ifEmpty { DEFAULT_CAPTION }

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

    // 声
    val savedVoices = mutableStateListOf<Voice>()
    private val conditions = mutableMapOf<String, SpeakerCondition>()
    var voicesError by mutableStateOf("")
        private set
    var cloning by mutableStateOf(false)
        private set
    var savingDesigned by mutableStateOf(false)
        private set
    var previewing by mutableStateOf(false)
        private set
    var createOpen by mutableStateOf(false)
        private set
    var createMode by mutableStateOf(CreateMode.Design)
        private set
    var createError by mutableStateOf("")
        private set

    // 声のサンプル（声を作るモーダルの「声のサンプルから作る」）
    var sample by mutableStateOf<VoiceSample?>(null)
        private set
    var sampleSource by mutableStateOf("")
        private set
    var sampleName by mutableStateOf("")
    var sampleCaption by mutableStateOf("")
    var sampleError by mutableStateOf("")
        private set
    var recordingElapsed by mutableIntStateOf(0)
        private set
    private var recording: Recording? = null
    var isRecording by mutableStateOf(false)
        private set
    private var ticker: Job? = null

    private var speaker: ReplySpeaker? = null

    val selectedSavedVoice: Voice? get() = savedVoices.firstOrNull { it.id == selectedVoice }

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
            if (engine == EngineStatus.Server) loadSavedVoices()
        }
    }

    /**
     * 今選んでいる声。保存した声の話者条件がまだ読めていなければ、特徴から作る声にする。
     * 声を作るモーダルで特徴から作っている間は、選んでいる声によらず、その声を試す。
     */
    private fun voiceSpec(): VoiceSpec {
        val designing = createOpen && createMode == CreateMode.Design
        val saved = if (designing) null else selectedSavedVoice
        val condition = saved?.let { conditions[it.id] }
        if (saved != null && condition != null) return VoiceSpec.Clone(saved.caption, "${saved.id}-${saved.createdAt}", condition)
        return VoiceSpec.Design(designCaption, voiceSeed)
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

    fun updateCaption(value: String) {
        caption = value
        prefs.caption = value.trim().ifEmpty { DEFAULT_CAPTION }
    }

    fun updateHandsFree(value: Boolean) {
        handsFree = value
        prefs.handsFree = value
    }

    fun updateSpeed(value: Double) {
        speed = value
        prefs.speed = value
    }

    /** 保存した声の話者条件を読み込む（端末のキャッシュか、無ければサーバーから）。 */
    private suspend fun ensureSpeaker(voice: Voice): Boolean {
        if (conditions.containsKey(voice.id)) return true
        return try {
            conditions[voice.id] = store.loadSpeaker(voice)
            true
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            voicesError = e.message?.let { "声「${voice.name}」を読み込めませんでした: $it" } ?: "声「${voice.name}」を読み込めませんでした。"
            false
        }
    }

    fun selectVoice(id: String) {
        selectedVoice = id
        prefs.selectedVoice = id
        val saved = selectedSavedVoice ?: return
        viewModelScope.launch { ensureSpeaker(saved) }
    }

    private suspend fun loadSavedVoices() {
        voicesError = ""
        val list = try {
            store.list()
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            voicesError = "保存した声の一覧を取得できませんでした。"
            return
        }
        savedVoices.clear()
        savedVoices.addAll(list)
        val selected = selectedSavedVoice
        if (selected != null && usable(selected)) {
            ensureSpeaker(selected)
        } else if (selectedVoice != DESIGNED_VOICE) {
            selectedVoice = DESIGNED_VOICE
            prefs.selectedVoice = DESIGNED_VOICE
        }
    }

    /** 声の保存・変更に失敗したときの案内文。 */
    private fun failedMessage(cause: Throwable, what: String): String = when {
        cause is ApiException && cause.serverMessage != null -> "$what: ${cause.serverMessage}"
        !cause.message.isNullOrEmpty() && cause !is ApiException -> "$what: ${cause.message}"
        else -> "$what。"
    }

    /** 今の声で短い文を読む。 */
    fun preview() {
        if (phase != VoicePhase.Idle || previewing) return
        previewing = true
        val inDialog = createOpen
        if (inDialog) createError = "" else error = ""
        viewModelScope.launch {
            try {
                val current = currentSpeaker()
                speaker = current
                current?.speak(listOf(PREVIEW_TEXT))
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                if (inDialog) createError = describeVoiceError(e) else error = describeVoiceError(e)
            } finally {
                previewing = false
            }
        }
    }

    /** 同じキャプションで別の声にして、試しに読む。 */
    fun nextVoice() {
        voiceSeed += 1
        prefs.voiceSeed = voiceSeed
        preview()
    }

    /** 作った声を一覧に加えて選び、試しに読む。 */
    private suspend fun adopt(saved: Voice, condition: SpeakerCondition) {
        closeCreate()
        conditions[saved.id] = condition
        savedVoices.add(saved)
        selectVoice(saved.id)
        preview()
    }

    /** 特徴から作った今の声を保存する（どの端末でも同じ声で読める）。 */
    fun saveDesigned() {
        if (savingDesigned) return
        savingDesigned = true
        createError = ""
        viewModelScope.launch {
            try {
                val style = designCaption
                val condition = tts.design(style, voiceSeed)
                val head = if (style.codePointCount(0, style.length) <= 16) style else style.substring(0, style.offsetByCodePoints(0, 16))
                val saved = store.save("$head（声 ${voiceSeed + 1}）", style, "design", 0.0, condition)
                adopt(saved, condition)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                createError = failedMessage(e, "声を保存できませんでした")
            } finally {
                savingDesigned = false
            }
        }
    }

    /** 声のサンプルから声を作ってサーバーに保存し、その声に切り替えて試しに読む。 */
    fun createFromSample() {
        val current = sample ?: return
        if (cloning) return
        cloning = true
        createError = ""
        viewModelScope.launch {
            try {
                val condition = tts.clone(current.audio)
                val seconds = (current.seconds * 10).roundToInt() / 10.0
                val saved = store.save(sampleName.trim().ifEmpty { "新しい声" }, sampleCaption.trim(), "sample", seconds, condition)
                resetSample()
                adopt(saved, condition)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                createError = failedMessage(e, "声を作れませんでした")
            } finally {
                cloning = false
            }
        }
    }

    private fun replaceVoice(updated: Voice) {
        val index = savedVoices.indexOfFirst { it.id == updated.id }
        if (index >= 0) savedVoices[index] = updated
    }

    fun renameVoice(voice: Voice, name: String) {
        val trimmed = name.trim()
        if (trimmed.isEmpty() || trimmed == voice.name) return
        viewModelScope.launch {
            try {
                replaceVoice(gateway.updateVoice(voice.id, VoicePatch(name = trimmed)))
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                voicesError = failedMessage(e, "名前を変えられませんでした")
            }
        }
    }

    fun saveVoiceStyle(voice: Voice, caption: String) {
        val trimmed = caption.trim()
        if (trimmed == voice.caption) return
        viewModelScope.launch {
            try {
                replaceVoice(gateway.updateVoice(voice.id, VoicePatch(caption = trimmed)))
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                voicesError = failedMessage(e, "話し方の指定を保存できませんでした")
            }
        }
    }

    /** 声を削除する（確認は画面側で済ませる）。 */
    fun removeVoice(voice: Voice) {
        viewModelScope.launch {
            try {
                store.delete(voice)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                voicesError = failedMessage(e, "声を削除できませんでした")
                return@launch
            }
            savedVoices.removeAll { it.id == voice.id }
            conditions.remove(voice.id)
            if (selectedVoice == voice.id) selectVoice(DESIGNED_VOICE)
        }
    }

    fun openCreate() {
        createMode = CreateMode.Design
        createError = ""
        createOpen = true
    }

    fun switchCreateMode(mode: CreateMode) {
        createMode = mode
        createError = ""
    }

    /** モーダルを閉じる。試している声は止め、選んでいる声に戻す。録音中なら止めて捨てる。 */
    fun closeCreate() {
        if (!createOpen) return
        if (previewing) speaker?.stop()
        cancelRecording()
        samplePlayer.stop()
        createOpen = false
    }

    // ── 声のサンプル ──

    private fun accept(next: VoiceSample, label: String) {
        if (next.seconds < MIN_SAMPLE_SECONDS) {
            sampleError = "サンプルが短すぎます（${"%.1f".format(next.seconds)} 秒）。$MIN_SAMPLE_SECONDS 秒以上の音声にしてください。"
            return
        }
        sample = next
        sampleSource = label
        if (sampleName.isEmpty()) sampleName = label.substringBeforeLast('.').take(40)
    }

    /** 音声ファイルを声のサンプルにする。 */
    fun pickSampleFile(uri: Uri, name: String) {
        sampleError = ""
        viewModelScope.launch {
            try {
                val decoded = withContext(Dispatchers.IO) { decodeSample(appContext, uri) }
                accept(decoded, name)
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                sampleError = e.message ?: "音声ファイルを読み込めませんでした（対応していない形式かもしれません）。"
            }
        }
    }

    /** 録音を始める・止める（RECORD_AUDIO を許可済みのときに呼ぶ）。 */
    fun toggleRecording() {
        sampleError = ""
        val current = recording
        if (current != null) {
            finishRecording()
            return
        }
        try {
            recording = Recording.start(viewModelScope) { finishRecording() }
            isRecording = true
            recordingElapsed = 0
            ticker = viewModelScope.launch {
                while (true) {
                    delay(1000)
                    recordingElapsed += 1
                }
            }
        } catch (e: Exception) {
            sampleError = e.message ?: "マイクを使えません。"
        }
    }

    private fun finishRecording() {
        val current = recording ?: return
        recording = null
        isRecording = false
        ticker?.cancel()
        viewModelScope.launch {
            try {
                accept(current.stop(), "録音した声")
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                sampleError = e.message ?: "録音できませんでした。"
            }
        }
    }

    private fun cancelRecording() {
        recording?.cancel()
        recording = null
        isRecording = false
        ticker?.cancel()
    }

    /** 選んだ・録ったサンプルを聞く。 */
    fun playSample() {
        val current = sample ?: return
        samplePlayer.stop()
        viewModelScope.launch(Dispatchers.IO) {
            samplePlayer.write(current.audio, current.audio.size, REFERENCE_SAMPLE_RATE)
        }
    }

    private fun resetSample() {
        sample = null
        sampleSource = ""
        sampleName = ""
        sampleCaption = ""
        samplePlayer.stop()
    }

    val recordingLimit: Int get() = MAX_RECORDING_SECONDS

    override fun onCleared() {
        cancelRecording()
        speaker?.stop()
        serverSpeaker.stop()
        deviceSpeaker.stop()
        deviceSpeaker.shutdown()
        samplePlayer.stop()
        super.onCleared()
    }
}
