package moe.kawaiimusic.agentdesk.voice

import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaRecorder
import android.net.Uri
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import java.nio.ByteOrder
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** 音声入力（SpeechRecognizer）の失敗。 */
class SpeechInputException(val code: Int) : Exception(describeSpeechError(code))

private fun describeSpeechError(code: Int): String = when (code) {
    SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> "マイクの使用が許可されていません。設定でマイクを許可してください。"
    SpeechRecognizer.ERROR_AUDIO -> "マイクから録音できません。"
    SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT, SpeechRecognizer.ERROR_SERVER ->
        "音声認識のサーバーに接続できません。"
    SpeechRecognizer.ERROR_RECOGNIZER_BUSY -> "音声認識が使用中です。少し待ってからもう一度お試しください。"
    else -> "音声を聞き取れませんでした（$code）。"
}

/**
 * 音声入力（clients/pwa/src/voice/speechInput.ts の Android 版）。1 回の発話を聞き取って文字にする。
 * 端末の音声認識サービス（多くは Google）を使う。呼び出しはメインスレッドから行う。
 */
class SpeechInput(private val context: Context) {
    private var recognizer: SpeechRecognizer? = null

    fun available(): Boolean = SpeechRecognizer.isRecognitionAvailable(context)

    /**
     * 1 回の発話を聞き取る。話している途中の文字は `onInterim` で受け取れる。何も聞き取れずに終わった場合は空文字。
     * [finish] を呼ぶと、そこまでの文字で終える。
     */
    suspend fun listenOnce(onInterim: (String) -> Unit): String = suspendCancellableCoroutine { cont ->
        val r = SpeechRecognizer.createSpeechRecognizer(context)
        recognizer = r
        var latest = ""
        fun done(text: String) {
            if (cont.isActive) cont.resume(text)
            r.destroy()
            if (recognizer === r) recognizer = null
        }
        r.setRecognitionListener(object : RecognitionListener {
            override fun onReadyForSpeech(params: Bundle?) = Unit
            override fun onBeginningOfSpeech() = Unit
            override fun onRmsChanged(rmsdB: Float) = Unit
            override fun onBufferReceived(buffer: ByteArray?) = Unit
            override fun onEndOfSpeech() = Unit
            override fun onEvent(eventType: Int, params: Bundle?) = Unit

            override fun onPartialResults(partialResults: Bundle?) {
                val text = partialResults?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()
                if (!text.isNullOrEmpty()) {
                    latest = text
                    onInterim(text)
                }
            }

            override fun onResults(results: Bundle?) {
                done(results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()?.takeIf { it.isNotEmpty() } ?: latest)
            }

            override fun onError(error: Int) {
                // 何も聞き取れなかった・途中で止めた場合は、そこまでの文字（空なら空文字）で終える。
                if (error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT ||
                    error == SpeechRecognizer.ERROR_CLIENT
                ) {
                    done(latest)
                    return
                }
                if (cont.isActive) cont.resumeWithException(SpeechInputException(error))
                r.destroy()
                if (recognizer === r) recognizer = null
            }
        })
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE, "ja-JP")
            .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
        r.startListening(intent)
        cont.invokeOnCancellation {
            r.cancel()
            r.destroy()
            if (recognizer === r) recognizer = null
        }
    }

    /** 聞き取りを終えて、そこまでの文字で返す（もう一度マイクを押したとき）。 */
    fun finish() {
        recognizer?.stopListening()
    }
}

/** 声のサンプル（48 kHz モノラル・16 bit）。 */
class VoiceSample(val audio: ShortArray) {
    val seconds: Double get() = audio.size.toDouble() / REFERENCE_SAMPLE_RATE
}

/** 録音の上限（秒）。上流の推奨は合計 30 秒前後。 */
const val MAX_RECORDING_SECONDS = 30

/** これより短いサンプルは声の特徴を取りにくい。 */
const val MIN_SAMPLE_SECONDS = 3

/** マイクでの録音（48 kHz モノラル）。[MAX_RECORDING_SECONDS] で自動的に止まり、`onAutoStop` が呼ばれる。 */
class Recording private constructor(private val record: AudioRecord) {
    private val chunks = mutableListOf<ShortArray>()
    private var total = 0
    private lateinit var job: Job

    /** 録音を止めて、録れた音声を返す。 */
    suspend fun stop(): VoiceSample {
        job.cancel()
        job.join()
        runCatching { record.stop() }
        record.release()
        val audio = ShortArray(total)
        var offset = 0
        synchronized(chunks) {
            for (chunk in chunks) {
                chunk.copyInto(audio, offset)
                offset += chunk.size
            }
        }
        return VoiceSample(audio)
    }

    /** 録音を捨てる。 */
    fun cancel() {
        job.cancel()
        runCatching { record.stop() }
        record.release()
    }

    companion object {
        /** 録音を始める。マイクを使えなければ例外（呼び出し側で RECORD_AUDIO を許可してもらうこと）。 */
        @SuppressLint("MissingPermission")
        fun start(scope: CoroutineScope, onAutoStop: () -> Unit): Recording {
            val minBuffer = AudioRecord.getMinBufferSize(REFERENCE_SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT)
            val record = try {
                AudioRecord(
                    MediaRecorder.AudioSource.MIC,
                    REFERENCE_SAMPLE_RATE,
                    AudioFormat.CHANNEL_IN_MONO,
                    AudioFormat.ENCODING_PCM_16BIT,
                    maxOf(minBuffer, REFERENCE_SAMPLE_RATE),
                )
            } catch (e: Exception) {
                throw IllegalStateException("マイクを使えません。設定でマイクを許可してください。", e)
            }
            if (record.state != AudioRecord.STATE_INITIALIZED) {
                record.release()
                throw IllegalStateException("マイクを使えません。設定でマイクを許可してください。")
            }
            val recording = Recording(record)
            record.startRecording()
            val limit = MAX_RECORDING_SECONDS * REFERENCE_SAMPLE_RATE
            recording.job = scope.launch(Dispatchers.IO) {
                val buffer = ShortArray(REFERENCE_SAMPLE_RATE / 10)
                while (isActive && recording.total < limit) {
                    val n = record.read(buffer, 0, minOf(buffer.size, limit - recording.total))
                    if (n <= 0) break
                    synchronized(recording.chunks) {
                        recording.chunks += buffer.copyOf(n)
                        recording.total += n
                    }
                }
                if (isActive && recording.total >= limit) launch(Dispatchers.Main) { onAutoStop() }
            }
            return recording
        }
    }
}

/**
 * 音声ファイル（mp3 / m4a / wav / ogg など）を 48 kHz モノラル・16 bit にする。長いファイルは先頭
 * [SERVER_SAMPLE_MAX_SECONDS] 秒だけ読む（それ以上はサーバーに送らない）。
 */
fun decodeSample(context: Context, uri: Uri): VoiceSample {
    val extractor = MediaExtractor()
    try {
        extractor.setDataSource(context, uri, null)
        val trackIndex = (0 until extractor.trackCount).firstOrNull {
            extractor.getTrackFormat(it).getString(MediaFormat.KEY_MIME)?.startsWith("audio/") == true
        } ?: throw IllegalArgumentException("音声ファイルを読み込めませんでした（対応していない形式かもしれません）。")
        extractor.selectTrack(trackIndex)
        val format = extractor.getTrackFormat(trackIndex)
        val codec = MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME)!!)
        var channels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
        var sampleRate = format.getInteger(MediaFormat.KEY_SAMPLE_RATE)
        val mono = FloatList()
        val maxInputSamples = { SERVER_SAMPLE_MAX_SECONDS * sampleRate }
        try {
            codec.configure(format, null, null, 0)
            codec.start()
            val info = MediaCodec.BufferInfo()
            var inputDone = false
            var outputDone = false
            while (!outputDone && mono.size < maxInputSamples()) {
                if (!inputDone) {
                    val inIndex = codec.dequeueInputBuffer(10_000)
                    if (inIndex >= 0) {
                        val input = codec.getInputBuffer(inIndex)!!
                        val size = extractor.readSampleData(input, 0)
                        if (size < 0) {
                            codec.queueInputBuffer(inIndex, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM)
                            inputDone = true
                        } else {
                            codec.queueInputBuffer(inIndex, 0, size, extractor.sampleTime, 0)
                            extractor.advance()
                        }
                    }
                }
                val outIndex = codec.dequeueOutputBuffer(info, 10_000)
                when {
                    outIndex == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
                        channels = codec.outputFormat.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                        sampleRate = codec.outputFormat.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                    }
                    outIndex >= 0 -> {
                        val output = codec.getOutputBuffer(outIndex)!!
                        output.position(info.offset)
                        output.limit(info.offset + info.size)
                        val pcm = output.order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
                        val frame = ShortArray(channels)
                        while (pcm.remaining() >= channels) {
                            pcm.get(frame)
                            mono.add(frame.sumOf { it.toInt() }.toFloat() / channels / 32768f)
                        }
                        codec.releaseOutputBuffer(outIndex, false)
                        if ((info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) outputDone = true
                    }
                }
            }
        } finally {
            runCatching { codec.stop() }
            codec.release()
        }
        return VoiceSample(resampleTo48k(mono, sampleRate))
    } finally {
        extractor.release()
    }
}

/** 伸びる float 配列（ボックス化しない）。 */
private class FloatList {
    private var data = FloatArray(1 shl 16)
    var size = 0
        private set
    val lastIndex: Int get() = size - 1

    fun add(value: Float) {
        if (size == data.size) data = data.copyOf(data.size * 2)
        data[size++] = value
    }

    operator fun get(index: Int): Float = data[index]
}

/** 線形補間で 48 kHz にする。 */
private fun resampleTo48k(input: FloatList, sampleRate: Int): ShortArray {
    if (input.size == 0) return ShortArray(0)
    val ratio = sampleRate.toDouble() / REFERENCE_SAMPLE_RATE
    val length = ((input.size / ratio).toLong()).toInt().coerceAtMost(SERVER_SAMPLE_MAX_SECONDS * REFERENCE_SAMPLE_RATE)
    return ShortArray(length) { i ->
        val position = i * ratio
        val left = position.toInt().coerceAtMost(input.lastIndex)
        val right = (left + 1).coerceAtMost(input.lastIndex)
        val t = (position - left).toFloat()
        val value = input[left] * (1 - t) + input[right] * t
        (value.coerceIn(-1f, 1f) * 32767).toInt().toShort()
    }
}
