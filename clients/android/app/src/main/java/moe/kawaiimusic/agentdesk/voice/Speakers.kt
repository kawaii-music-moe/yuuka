package moe.kawaiimusic.agentdesk.voice

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Bundle
import android.os.SystemClock
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import moe.kawaiimusic.agentdesk.data.OpenStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.Locale
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** 前回の読み上げの記録（設定画面の「詳しい情報」に出す）。 */
data class SpeechStats(val firstAudioMs: Long, val audioSec: Double)

/** 返答を読み上げる仕組み（サーバーで作る Irodori の声・端末標準の読み上げ）。 */
interface ReplySpeaker {
    /** 文を順に読み上げ、読み終えたら戻る。[stop] で止めたときは null。 */
    suspend fun speak(sentences: List<String>): SpeechStats?

    /** 読み上げを止める（別スレッドから呼べる）。 */
    fun stop()
}

/** 16 bit PCM（モノラル）を届いた分から鳴らす。 */
class PcmPlayer {
    private var track: AudioTrack? = null
    private var rate = 0
    private var written = 0L

    @Synchronized
    private fun ensure(sampleRate: Int): AudioTrack {
        track?.let {
            if (rate == sampleRate) {
                // 前の読み上げの後に [pause] していれば鳴らし直す。
                if (it.playState != AudioTrack.PLAYSTATE_PLAYING) it.play()
                return it
            }
        }
        releaseLocked()
        val minBuffer = AudioTrack.getMinBufferSize(sampleRate, AudioFormat.CHANNEL_OUT_MONO, AudioFormat.ENCODING_PCM_16BIT)
        val created = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ASSISTANT)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
                    .build(),
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(sampleRate)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
                    .build(),
            )
            .setBufferSizeInBytes(maxOf(minBuffer, sampleRate)) // 0.5 秒分
            .setTransferMode(AudioTrack.MODE_STREAM)
            .build()
        created.play()
        track = created
        rate = sampleRate
        written = 0
        return created
    }

    /** 鳴らす（バッファが空くまで待つ）。 */
    fun write(samples: ShortArray, count: Int, sampleRate: Int) {
        if (count <= 0) return
        val target = ensure(sampleRate)
        var offset = 0
        while (offset < count) {
            val n = target.write(samples, offset, count - offset)
            if (n <= 0) return // 止められた（release 済み）
            offset += n
        }
        synchronized(this) { if (track === target) written += count }
    }

    /** 書いた分を鳴らし終えるまで待つ。 */
    suspend fun drain() {
        while (true) {
            val (current, total) = synchronized(this) { track to written }
            if (current == null) return
            val played = try {
                current.playbackHeadPosition.toLong() and 0xFFFFFFFFL
            } catch (_: IllegalStateException) {
                return
            }
            if (played >= total) return
            delay(50)
        }
    }

    /**
     * 鳴らし終えた後、次の読み上げまで再生を止めておく（再生状態のままだと端末によっては出力がスタンバイに入らない）。
     * AudioTrack は作り直さずに持ち続け、次の [write] で鳴らし直す。
     */
    @Synchronized
    fun pause() {
        track?.let { runCatching { it.pause() } }
    }

    /** 鳴っている音を捨てて止める。 */
    @Synchronized
    fun stop() = releaseLocked()

    private fun releaseLocked() {
        track?.let {
            runCatching { it.pause() }
            runCatching { it.flush() }
            runCatching { it.release() }
        }
        track = null
        rate = 0
        written = 0
    }
}

/** サーバーで作った音声を読み上げる。文ごとに要求し、届いた音声から順に鳴らす。 */
class ServerSpeaker(
    private val tts: ServerTts,
    private val player: PcmPlayer,
    private val voice: () -> VoiceSpec,
    private val durationScale: () -> Double,
) : ReplySpeaker {
    @Volatile
    private var stopped = false

    @Volatile
    private var current: OpenStream? = null

    override suspend fun speak(sentences: List<String>): SpeechStats? = withContext(Dispatchers.IO) {
        stopped = false
        val started = SystemClock.elapsedRealtime()
        var firstAudioMs = -1L
        var totalSamples = 0L
        var sampleRate = REFERENCE_SAMPLE_RATE
        val spec = voice()
        val scale = durationScale()
        try {
            for ((index, text) in sentences.withIndex()) {
                if (stopped) return@withContext null
                val stream = tts.openSpeak(text, spec, index, scale)
                current = stream
                stream.use {
                    sampleRate = stream.response.header("x-sample-rate")?.toIntOrNull() ?: REFERENCE_SAMPLE_RATE
                    val source = stream.response.body?.source() ?: return@use
                    val bytes = ByteArray(16 * 1024)
                    val shorts = ShortArray(bytes.size / 2 + 1)
                    var carry = -1 // 16 bit 境界で切れた 1 バイト
                    while (!stopped) {
                        val n = source.read(bytes)
                        if (n == -1) break
                        var start = 0
                        var count = 0
                        if (carry >= 0 && n > 0) {
                            shorts[count++] = ((bytes[0].toInt() shl 8) or carry).toShort()
                            carry = -1
                            start = 1
                        }
                        val usable = (n - start) - ((n - start) % 2)
                        if (usable > 0) {
                            val buffer = ByteBuffer.wrap(bytes, start, usable).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
                            val k = buffer.remaining()
                            buffer.get(shorts, count, k)
                            count += k
                        }
                        if ((n - start) % 2 == 1) carry = bytes[n - 1].toInt() and 0xFF
                        if (count > 0) {
                            if (firstAudioMs < 0) firstAudioMs = SystemClock.elapsedRealtime() - started
                            player.write(shorts, count, sampleRate)
                            totalSamples += count
                        }
                    }
                }
                current = null
            }
            if (!stopped) {
                player.drain()
                player.pause()
            }
        } catch (e: Exception) {
            if (stopped) return@withContext null
            throw e
        } finally {
            current = null
        }
        if (stopped || firstAudioMs < 0) null else SpeechStats(firstAudioMs, totalSamples.toDouble() / sampleRate)
    }

    override fun stop() {
        stopped = true
        current?.cancel()
        player.stop()
    }
}

/** 端末標準の読み上げ（Android の TextToSpeech）。サーバーでの音声生成が使えないときに使う。 */
class SystemSpeaker(context: Context) : ReplySpeaker {
    private val ready = CompletableDeferred<Boolean>()
    private val tts: TextToSpeech = TextToSpeech(context.applicationContext) { status ->
        ready.complete(status == TextToSpeech.SUCCESS)
    }

    /** 話す速さ（`durationScale`。大きいほどゆっくり）。 */
    var durationScale: Double = 1.0

    /** 使えるか（初期化が終わるまで待つ）。日本語の音声が無くても既定の言語で読む。 */
    suspend fun available(): Boolean {
        val ok = ready.await()
        if (ok) runCatching { tts.language = Locale.JAPAN }
        return ok
    }

    override suspend fun speak(sentences: List<String>): SpeechStats? {
        if (!available()) throw IllegalStateException("端末の読み上げを使えません。")
        if (sentences.isEmpty()) return null
        val started = SystemClock.elapsedRealtime()
        var firstAudioMs = -1L
        tts.setSpeechRate((1.0 / durationScale).toFloat())
        val lastId = "s${sentences.lastIndex}"
        val finished = suspendCancellableCoroutine<Boolean> { cont ->
            tts.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
                override fun onStart(utteranceId: String?) {
                    if (firstAudioMs < 0) firstAudioMs = SystemClock.elapsedRealtime() - started
                }

                override fun onDone(utteranceId: String?) {
                    if (utteranceId == lastId && cont.isActive) cont.resume(true)
                }

                override fun onStop(utteranceId: String?, interrupted: Boolean) {
                    if (cont.isActive) cont.resume(false)
                }

                @Deprecated("Deprecated in Java")
                override fun onError(utteranceId: String?) {
                    if (cont.isActive) cont.resumeWithException(IllegalStateException("読み上げに失敗しました。"))
                }
            })
            sentences.forEachIndexed { index, text ->
                tts.speak(text, if (index == 0) TextToSpeech.QUEUE_FLUSH else TextToSpeech.QUEUE_ADD, Bundle(), "s$index")
            }
            cont.invokeOnCancellation { tts.stop() }
        }
        return if (finished && firstAudioMs >= 0) SpeechStats(firstAudioMs, (SystemClock.elapsedRealtime() - started - firstAudioMs) / 1000.0) else null
    }

    override fun stop() {
        tts.stop()
    }

    fun shutdown() = tts.shutdown()
}
