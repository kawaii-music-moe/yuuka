package moe.kawaiimusic.agentdesk.watch

/** チャット画面の状態。 */
sealed interface Phase {
    data object Idle : Phase

    /** スマホへ送っている（サーバーが受け付けるまで）。 */
    data object Sending : Phase

    /** 返事を待っている。 */
    data object Waiting : Phase

    /** 返事を読み上げている。 */
    data object Speaking : Phase

    data class Failed(val message: String) : Phase
}

/** スマホの応答を待っていて、次の指示を受け付けられないか。 */
internal val Phase.busy: Boolean
    get() = this == Phase.Sending || this == Phase.Waiting

/** 画面に出す発言。`speaker` は返事をしたエージェントの名前。 */
data class Turn(val fromUser: Boolean, val text: String, val speaker: String? = null)
