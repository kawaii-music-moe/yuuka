package moe.kawaiimusic.agentdesk.util

import android.content.Context
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatRole

// チャットの既読位置（どこまで読んだか）。エージェントごとに、最後に表示しきった発言の id を端末に覚えておき、
// 次に開いたとき、それより後のエージェントの発言（未読）の先頭から読めるようにする。
// clients/pwa/src/utils/chatUnread.ts と同じ判定。

/**
 * 発言の通し番号（`message_logs.id`）。文字列のままだと "10" < "9" になるので数値で比べる。
 * 送信中の自分の発言（`local-…`）など、まだサーバーに保存されていないものは null。
 */
fun messageSeq(id: String): Long? = id.takeIf { it.isNotEmpty() && it.all(Char::isDigit) }?.toLongOrNull()

/**
 * 最後に読んだ発言より後の、最初のエージェントの発言（未読の先頭）。自分の発言は未読にしない。
 * 一度も読んだ記録が無い（初めて開いた）ときは、全部を未読にはせず null（今までどおり最新を出す）。
 */
fun firstUnreadMessage(messages: List<ChatMessage>, lastReadId: Long?): ChatMessage? {
    if (lastReadId == null) return null
    return messages.firstOrNull { message ->
        val seq = messageSeq(message.id)
        message.role == ChatRole.Agent && seq != null && seq > lastReadId
    }
}

/** 表示しきった発言（`seenIds`）までを読んだことにした既読位置。戻ることはない（変わらなければ同じ値）。 */
fun advanceReadId(current: Long?, seenIds: List<String>): Long? {
    var next = current
    for (id in seenIds) {
        val seq = messageSeq(id) ?: continue
        if (next == null || seq > next) next = seq
    }
    return next
}

/** エージェントごとの既読位置（この端末だけに覚える）。 */
class ChatReadStore(context: Context, private val agentId: String) {
    private val prefs = preferences(context)

    /** このエージェントで最後に読んだ発言の id（記録が無ければ null）。 */
    fun load(): Long? = if (prefs.contains(agentId)) prefs.getLong(agentId, 0) else null

    fun save(id: Long) {
        prefs.edit().putLong(agentId, id).apply()
    }

    companion object {
        private fun preferences(context: Context) = context.getSharedPreferences("chat_read", Context.MODE_PRIVATE)

        /** 全エージェントの既読位置を消す（ログアウト）。 */
        fun clearAll(context: Context) = preferences(context).edit().clear().apply()
    }
}
