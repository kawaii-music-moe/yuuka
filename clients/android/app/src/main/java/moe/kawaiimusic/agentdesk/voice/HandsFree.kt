package moe.kawaiimusic.agentdesk.voice

/**
 * チャット入力欄のハンズフリーモード（マイクの長押しで入る）の状態遷移（clients/pwa/src/voice/handsFree.ts の Android 版）。
 * 聞き取り → 送信 → 返事を待つ → 読み上げ → また聞き取り、を止めるまで繰り返す。無音・画面を離れた・エラーのときは止める。
 */
enum class HandsFreePhase { Idle, Listening, Sending, Speaking, Stopped }

sealed interface HandsFreeEvent {
    data object Start : HandsFreeEvent
    data class Heard(val text: String) : HandsFreeEvent
    data class Replied(val speak: Boolean) : HandsFreeEvent
    data object Spoken : HandsFreeEvent
    data object Stop : HandsFreeEvent
    data object Leave : HandsFreeEvent
    data object Error : HandsFreeEvent
}

/** 次の状態。止まっている（Idle/Stopped）ときは Start だけを受け付ける。 */
fun nextHandsFree(phase: HandsFreePhase, event: HandsFreeEvent): HandsFreePhase {
    if (event is HandsFreeEvent.Stop || event is HandsFreeEvent.Leave || event is HandsFreeEvent.Error) {
        return if (phase == HandsFreePhase.Idle) HandsFreePhase.Idle else HandsFreePhase.Stopped
    }
    return when (phase) {
        HandsFreePhase.Idle, HandsFreePhase.Stopped -> if (event is HandsFreeEvent.Start) HandsFreePhase.Listening else phase
        // 無音のまま聞き取りが終わったら止める。
        HandsFreePhase.Listening -> if (event is HandsFreeEvent.Heard) {
            if (event.text.isNotBlank()) HandsFreePhase.Sending else HandsFreePhase.Stopped
        } else phase
        HandsFreePhase.Sending -> if (event is HandsFreeEvent.Replied) {
            if (event.speak) HandsFreePhase.Speaking else HandsFreePhase.Listening
        } else phase
        HandsFreePhase.Speaking -> if (event is HandsFreeEvent.Spoken) HandsFreePhase.Listening else phase
    }
}

/** モード中（止めるボタンを出す）か。 */
val HandsFreePhase.active: Boolean get() = this != HandsFreePhase.Idle && this != HandsFreePhase.Stopped
