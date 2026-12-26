package moe.kawaiimusic.agentdesk.device

/**
 * 時計から頼まれた指示への返事を、誰が知らせるか。
 *
 * 同じ返事は 2 つの道で届く: サーバーの `chatReply`（[DeviceEventProcessor]）と、返事を待っている時計の作業
 * （wear の WatchChatWorker）。知らせるのは作業だけにし、`chatReply` はここに預ける。作業が知らせられずに終わったら、
 * 預かった分を返して通知させる（二重よりも、届かないほうが困る）。
 *
 * 記録はメモリにだけ持つ。プロセスが終わると待っている作業も止まるので、そのあとの `chatReply` はふつうに通知される。
 * 再実行された作業がもう一度知らせることはある。
 */
object WatchReplies {
    private class Wait(val botId: String) {
        /** 待っている間に届いた `chatReply` の preview。 */
        val held = mutableListOf<String>()
    }

    /** 返事を待っている作業（`requestId` ごと）。 */
    private val waits = mutableMapOf<String, Wait>()

    /** `chatReply` より先に作業が知らせた返事（Bot ごとに最後のもの）。遅れて届く `chatReply` を見分けるために覚えておく。 */
    private val announced = mutableMapOf<String, String>()

    /** 作業が [botId] の返事を待ち始めた。 */
    @Synchronized
    fun start(requestId: String, botId: String) {
        waits[requestId] = Wait(botId)
    }

    /** `chatReply` が届いた。時計の作業が知らせる（もう知らせた）返事なら true を返すので、通知しない。 */
    @Synchronized
    fun take(botId: String, preview: String): Boolean {
        if (announced[botId]?.let { isPreviewOf(preview, it) } == true) {
            announced -= botId
            return true
        }
        val wait = waits.values.firstOrNull { it.botId == botId } ?: return false
        wait.held += preview
        return true
    }

    /**
     * 作業が待ち終えた。[reply] は作業が知らせた返事（知らせられなかったら null）。
     * 預かった `chatReply` のうち、まだ知らせていないものを返す。
     */
    @Synchronized
    fun finish(requestId: String, reply: String?): List<String> {
        val wait = waits.remove(requestId) ?: return emptyList()
        if (reply == null) return wait.held
        val (same, others) = wait.held.partition { isPreviewOf(it, reply) }
        if (same.isEmpty()) announced[wait.botId] = reply
        return others
    }
}

/** `chatReply` の [preview] が返事 [content] のものか（サーバーは前後の空白を除き、長ければ先頭だけにして「…」を付ける）。 */
private fun isPreviewOf(preview: String, content: String): Boolean {
    val text = content.trim()
    return preview == text || (preview.endsWith("…") && text.startsWith(preview.removeSuffix("…")))
}
