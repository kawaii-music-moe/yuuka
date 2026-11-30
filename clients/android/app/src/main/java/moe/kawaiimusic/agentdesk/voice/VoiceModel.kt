package moe.kawaiimusic.agentdesk.voice

import android.content.Context
import android.util.Base64
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.NewVoice
import moe.kawaiimusic.agentdesk.data.Voice
import java.io.File

// 音声画面の設定・保存した声・読み上げの準備状況（clients/pwa/src/voice/preferences.ts・voiceStore.ts・
// engineStatus.ts と同じ規則）。

/** 特徴（キャプション）から作る声を選んでいるときの値。それ以外は保存した声の id。 */
const val DESIGNED_VOICE = "designed"
const val DEFAULT_CAPTION = "落ち着いた、近い距離感の若い女性話者"

/** 話す速さ（上流の duration_scale。大きいほどゆっくり）。 */
val SPEEDS = listOf(0.85 to "速い", 0.93 to "やや速い", 1.0 to "ふつう", 1.1 to "ややゆっくり", 1.2 to "ゆっくり")

/** この端末だけに保存する音声画面の設定。 */
class VoicePreferences(context: Context) {
    private val prefs = context.getSharedPreferences("voice", Context.MODE_PRIVATE)

    var caption: String
        get() = prefs.getString("caption", null) ?: DEFAULT_CAPTION
        set(value) = prefs.edit().putString("caption", value).apply()

    /** 声の番号。キャプションが同じでも番号ごとに別の声になる。 */
    var voiceSeed: Int
        get() = prefs.getInt("voiceSeed", 0)
        set(value) = prefs.edit().putInt("voiceSeed", value).apply()

    /** 読み終えたら次の発話を聞き始める。 */
    var handsFree: Boolean
        get() = prefs.getBoolean("handsFree", false)
        set(value) = prefs.edit().putBoolean("handsFree", value).apply()

    /** [DESIGNED_VOICE] か保存した声の id。 */
    var selectedVoice: String
        get() = prefs.getString("selectedVoice", null) ?: DESIGNED_VOICE
        set(value) = prefs.edit().putString("selectedVoice", value).apply()

    var speed: Double
        get() = prefs.getFloat("speed", 1f).toDouble()
        set(value) = prefs.edit().putFloat("speed", value.toFloat()).apply()
}

/** 話者条件を作ったモデルの系統。一致しない声は話者条件の意味が違うので使わない。 */
const val SPEAKER_MODEL = "irodori-v4.1-small-mf"
private const val SPEAKER_DIM = 768

/** サーバーの上限（crates/yuuka-client-api/src/voices.rs）。 */
const val VOICE_NAME_MAX = 40
const val VOICE_CAPTION_MAX = 200

/** 今のモデルで使える声か。 */
fun usable(voice: Voice) = voice.speakerModel == SPEAKER_MODEL

/** 保存した声の説明（一覧に出す）。 */
fun voiceSummary(voice: Voice): String = when {
    !usable(voice) -> "今の音声モデルでは使えません"
    voice.source == "sample" -> "${voice.seconds} 秒のサンプルから"
    else -> "特徴から作った声"
}

private fun clip(text: String, max: Int): String {
    val trimmed = text.trim()
    return if (trimmed.codePointCount(0, trimmed.length) <= max) trimmed else trimmed.substring(0, trimmed.offsetByCodePoints(0, max))
}

/**
 * 音声チャットの声の保存。サーバー（`/api/client/voices`・本人だけが使える）に保存し、どの端末からでも使えるようにする。
 * 話者条件の本体はこの端末にもキャッシュする（毎回取りに行かない）。サンプルの音声そのものはどこにも保存しない。
 */
class VoiceStore(context: Context, private val gateway: AgentGateway) {
    private val dir = File(context.filesDir, "voices")

    /**
     * キャッシュのファイル名。id だけだと、サーバーの DB を作り直したときなどに別の声の id と重なるので、
     * 作成日時も含めて同じ声のときだけ当たるようにする。
     */
    private fun cacheFile(voice: Voice) = File(dir, "${voice.id}-${voice.createdAt.replace(Regex("[^0-9A-Za-z]"), "")}.f32")

    suspend fun list(): List<Voice> = gateway.listVoices()

    /** 声の話者条件（端末にあればそれを、無ければサーバーから取ってキャッシュする）。 */
    suspend fun loadSpeaker(voice: Voice): SpeakerCondition {
        val bytes = voice.tokens * SPEAKER_DIM * 4
        val file = cacheFile(voice)
        val cached = file.takeIf { it.isFile && it.length() == bytes.toLong() }?.readBytes()
        val state = cached ?: gateway.getVoiceState(voice.id).also { fetched ->
            if (fetched.size != bytes) throw IllegalStateException("声「${voice.name}」のデータが壊れています")
            runCatching {
                dir.mkdirs()
                file.writeBytes(fetched)
            }
        }
        return SpeakerCondition(state, voice.mask)
    }

    suspend fun save(name: String, caption: String, source: String, seconds: Double, speaker: SpeakerCondition): Voice {
        val voice = gateway.createVoice(
            NewVoice(
                // ファイル名から付けた既定の名前などが上限を超えると 400 になるので、ここで切る。
                name = clip(name, VOICE_NAME_MAX).ifEmpty { "新しい声" },
                caption = clip(caption, VOICE_CAPTION_MAX),
                source = source,
                seconds = seconds,
                speakerModel = SPEAKER_MODEL,
                mask = speaker.mask,
                stateBase64 = Base64.encodeToString(speaker.state, Base64.NO_WRAP),
            ),
        )
        runCatching {
            dir.mkdirs()
            cacheFile(voice).writeBytes(speaker.state)
        }
        return voice
    }

    suspend fun delete(voice: Voice) {
        gateway.deleteVoice(voice.id)
        runCatching { cacheFile(voice).delete() }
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
