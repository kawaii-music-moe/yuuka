package moe.kawaiimusic.agentdesk.voice

import kotlinx.coroutines.CancellationException
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import moe.kawaiimusic.agentdesk.data.ApiClient
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.OpenStream

/*
 * サーバーでの音声生成（clients/pwa/src/voice/serverTts.ts と同じ API）。yuuka 本体が `/api/client/tts/...` を
 * ログイン済みの要求だけ音声生成サーバー（clients/pwa/server/tts）へ中継する。音声は 16 bit PCM（48 kHz モノラル）で
 * 区切りごとに届くので、届いた分から鳴らす。
 */

/** 読み上げのサンプルレート（応答に `x-sample-rate` が無いときの既定）。 */
const val REFERENCE_SAMPLE_RATE = 48_000

/** 話者条件（f32 リトルエンディアンの tokens × 768 と、その mask）。 */
class SpeakerCondition(val state: ByteArray, val mask: List<Boolean>)

/**
 * 読み上げる声。`Design` はキャプションと声の番号から作る声、`Clone` は保存した声の話者条件。
 * どちらもキャプションは話し方の指定として使う。`key` はサーバーが話者条件を覚えておくための名前。
 */
sealed interface VoiceSpec {
    val caption: String

    data class Design(override val caption: String, val voiceSeed: Int) : VoiceSpec

    class Clone(override val caption: String, val key: String, val condition: SpeakerCondition) : VoiceSpec
}

class ServerTts(private val api: ApiClient) {
    /**
     * サーバーに話者条件を渡した声の key。知らない声は最初から話者条件を付けて送り、以降は key だけ送る
     * （サーバーが再起動して忘れていれば 428 が返るので、付けて送り直す）。
     */
    private val sentToServer = mutableSetOf<String>()

    /** サーバーでの音声生成が使えるか（設定されていて、音声生成サーバーが動いているか）。 */
    suspend fun available(): Boolean = try {
        api.request("/api/client/tts/status", { true })
    } catch (e: CancellationException) {
        throw e
    } catch (_: Exception) {
        false
    }

    private fun speakBody(text: String, voice: VoiceSpec, seed: Int, durationScale: Double, withState: Boolean): String =
        buildJsonObject {
            put("text", text)
            put(
                "voice",
                buildJsonObject {
                    when (voice) {
                        is VoiceSpec.Design -> {
                            put("kind", "design")
                            put("caption", voice.caption)
                            put("voiceSeed", voice.voiceSeed)
                        }
                        is VoiceSpec.Clone -> {
                            put("kind", "clone")
                            put("caption", voice.caption)
                            put("key", voice.key)
                            if (withState) {
                                put("stateBase64", base64(voice.condition.state))
                                put("mask", JsonArray(voice.condition.mask.map { JsonPrimitive(it) }))
                            }
                        }
                    }
                },
            )
            put("seed", seed)
            put("durationScale", durationScale)
        }.toString()

    /** 1 文の生成を要求し、PCM が届き始めた応答を返す（`x-sample-rate` に周波数）。 */
    suspend fun openSpeak(text: String, voice: VoiceSpec, seed: Int, durationScale: Double): OpenStream {
        val key = (voice as? VoiceSpec.Clone)?.key
        val first = key != null && key !in sentToServer
        val stream = try {
            api.openStream("/api/client/tts/speak", speakBody(text, voice, seed, durationScale, withState = first))
        } catch (e: ApiException) {
            if (e.status != 428) throw e
            api.openStream("/api/client/tts/speak", speakBody(text, voice, seed, durationScale, withState = true))
        }
        if (key != null) sentToServer += key
        return stream
    }
}
