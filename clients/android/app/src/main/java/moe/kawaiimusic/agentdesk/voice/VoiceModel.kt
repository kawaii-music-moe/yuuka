package moe.kawaiimusic.agentdesk.voice

import android.content.Context
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.Voice
import java.io.File
import kotlin.math.abs

// 音声画面の設定・エージェントの声・読み上げの準備状況（clients/pwa/src/voice/preferences.ts・voiceStore.ts・
// engineStatus.ts と同じ規則）。

/** エージェントに声が選ばれていないときに読む、特徴（キャプション）から作る既定の声。 */
const val DEFAULT_CAPTION = "落ち着いた、近い距離感の若い女性話者"

/** 話す速さ（上流の duration_scale。大きいほどゆっくり）。 */
val SPEEDS = listOf(0.85 to "速い", 0.93 to "やや速い", 1.0 to "ふつう", 1.1 to "ややゆっくり", 1.2 to "ゆっくり")

/**
 * 保存した速さ（Float）に一番近い選択肢の値。Double に戻しただけでは 0.85 が 0.8500000238… になり、[SPEEDS] のどれとも
 * 一致しない。
 */
internal fun savedSpeed(saved: Float): Double = SPEEDS.map { it.first }.minBy { abs(it - saved) }

/** この端末だけに保存する音声画面の設定。 */
class VoicePreferences(context: Context) {
    private val prefs = context.getSharedPreferences("voice", Context.MODE_PRIVATE)

    /** 読み終えたら次の発話を聞き始める。 */
    var handsFree: Boolean
        get() = prefs.getBoolean("handsFree", false)
        set(value) = prefs.edit().putBoolean("handsFree", value).apply()

    /** 話す速さ（[SPEEDS] のどれか）。 */
    var speed: Double
        get() = savedSpeed(prefs.getFloat("speed", 1f))
        set(value) = prefs.edit().putFloat("speed", value.toFloat()).apply()
}

/** 話者条件を作ったモデルの系統。一致しない声は話者条件の意味が違うので使わない。 */
const val SPEAKER_MODEL = "irodori-v4.1-small-mf"
private const val SPEAKER_DIM = 768

/** 今のモデルで使える声か。 */
fun usable(voice: Voice) = voice.speakerModel == SPEAKER_MODEL

/** 声の説明（画面に出す）。 */
fun voiceSummary(voice: Voice): String = if (voice.source == "sample") "${voice.seconds} 秒のサンプルから" else "特徴から作った声"

/** エージェントの声と、その話者条件。 */
class AgentVoice(val voice: Voice, val speaker: SpeakerCondition) {
    /** 読み上げに使う声。key はサーバーでの生成が話者条件を覚えておくため（同じ声なら毎回送らない）。 */
    fun toSpec(): VoiceSpec = VoiceSpec.Clone(voice.caption, "bot-voice-${voice.id}-${voice.createdAt}", speaker)
}

/** エージェントに声が選ばれていない（読み込めない）ときに読む、特徴から作る既定の声。 */
val DEFAULT_VOICE_SPEC: VoiceSpec = VoiceSpec.Design(DEFAULT_CAPTION, 0)

/**
 * 読み上げの声の読み込み。声は Bot ごとにサーバーに保存され（管理画面の Bot の「声」で作って選ぶ）、アプリは
 * そのエージェントの声を `/api/client/voice` で読む。話者条件の本体はこの端末にキャッシュする（毎回取りに行かない）。
 */
class VoiceStore(context: Context, private val gateway: AgentGateway) {
    private val dir = cacheDir(context)

    /**
     * キャッシュのファイル名。id だけだと、サーバーの DB を作り直したときなどに別の声の id と重なるので、
     * 作成日時も含めて同じ声のときだけ当たるようにする。
     */
    private fun cacheFile(voice: Voice) = File(dir, "${voice.id}-${voice.createdAt.replace(Regex("[^0-9A-Za-z]"), "")}.f32")

    /** エージェントの声。選ばれていない・今のモデルでは使えない声なら null（既定の声で読む）。 */
    suspend fun loadAgentVoice(): AgentVoice? {
        val voice = gateway.getAgentVoice()?.takeIf(::usable) ?: return null
        val bytes = voice.tokens * SPEAKER_DIM * 4
        val file = cacheFile(voice)
        // キャッシュは数百 KB〜1 MB あるので、読み書きは呼び出し元（画面の Main）ではなく IO で行う。
        val cached = withContext(Dispatchers.IO) { file.takeIf { it.isFile && it.length() == bytes.toLong() }?.readBytes() }
        val state = cached ?: gateway.getAgentVoiceState().also { fetched ->
            if (fetched.size != bytes) throw IllegalStateException("声「${voice.name}」のデータが壊れています")
            withContext(Dispatchers.IO) {
                runCatching {
                    dir.mkdirs()
                    file.writeBytes(fetched)
                }
            }
        }
        return AgentVoice(voice, SpeakerCondition(state, voice.mask))
    }

    companion object {
        /** 話者条件のキャッシュの置き場（ログアウトのときに消す）。 */
        fun cacheDir(context: Context) = File(context.filesDir, "voices")
    }
}

/** 読み上げの準備状況（どこで声を作るか）。 */
sealed interface EngineStatus {
    data object Checking : EngineStatus

    /** サーバーで Irodori-TTS を動かす。 */
    data object Server : EngineStatus

    /** 端末標準の読み上げ（Android の TextToSpeech）。 */
    data class Device(val reason: String) : EngineStatus

    data class None(val reason: String) : EngineStatus
}

/** Irodori-TTS の声で読める。 */
val EngineStatus.usesIrodori: Boolean get() = this == EngineStatus.Server

/** 準備状況の案内文。Irodori の声で読めるなら、初回の待ち時間の案内。 */
fun describeEngine(status: EngineStatus): String = when (status) {
    EngineStatus.Checking -> "読み上げの準備を確認しています。"
    EngineStatus.Server -> "サーバーで声を作ります。しばらく使わなかったあとの最初の 1 回は、準備に 10〜20 秒かかります。"
    is EngineStatus.Device -> "端末標準の読み上げを使います（${status.reason}）。"
    is EngineStatus.None -> "読み上げは使えません。返答は画面に表示します（${status.reason}）。"
}

/** マイクの下に出す「今の声」。 */
fun describeCurrentVoice(status: EngineStatus, voiceName: String): String = when (status) {
    EngineStatus.Checking -> "声: $voiceName"
    EngineStatus.Server -> "声: $voiceName（サーバーで生成）"
    is EngineStatus.Device -> "端末標準の読み上げ"
    is EngineStatus.None -> "読み上げなし（返答は画面に表示します）"
}
