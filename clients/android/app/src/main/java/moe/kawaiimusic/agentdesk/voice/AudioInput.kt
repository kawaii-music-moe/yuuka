package moe.kawaiimusic.agentdesk.voice

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import kotlinx.coroutines.suspendCancellableCoroutine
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
