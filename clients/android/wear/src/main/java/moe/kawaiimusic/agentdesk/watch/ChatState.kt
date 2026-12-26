package moe.kawaiimusic.agentdesk.watch

import moe.kawaiimusic.agentdesk.wear.WatchChatMode

/** 時計の 2 つのモード（[WatchChatMode] の値）。 */
enum class ChatMode(val wire: String) {
    /** 指示を送るだけ。返事はスマホに通知され、スマホで読む。 */
    Notify(WatchChatMode.NOTIFY),

    /** 会話。返事を時計に表示して読み上げ、続けて聞き取る。 */
    Conversation(WatchChatMode.CONVERSATION),
}

/** チャット画面の状態。 */
sealed interface Phase {
    data object Idle : Phase

    /** スマホへ送っている（サーバーが受け付けるまで）。 */
    data object Sending : Phase

    /** 返事を待っている（会話モード）。 */
    data object Waiting : Phase

    /** 返事を読み上げている（会話モード）。 */
    data object Speaking : Phase

    /** 送り終えた（通知モード）。 */
    data class Sent(val message: String) : Phase

    data class Failed(val message: String) : Phase
}

/** スマホの応答を待っていて、次の指示を受け付けられないか。 */
internal val Phase.busy: Boolean
    get() = this == Phase.Sending || this == Phase.Waiting

/** 画面に出す発言。`speaker` は返事をしたエージェントの名前。 */
data class Turn(val fromUser: Boolean, val text: String, val speaker: String? = null)
