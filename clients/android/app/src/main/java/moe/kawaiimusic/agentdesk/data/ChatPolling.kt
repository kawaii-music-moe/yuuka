package moe.kawaiimusic.agentdesk.data

import kotlinx.coroutines.delay
import kotlin.coroutines.cancellation.CancellationException

/*
 * チャット応答のポーリング（client/pwa/src/api/chatPolling.ts の移植）。
 *
 * `POST /api/client/chat/messages` は 202 を返し、重いターンはサーバーのバックグラウンドで実行される。
 * 応答は `GET /api/client/chat/messages`（履歴）に「`sinceId` より大きい id の `role:'agent'`」として
 * 現れる。プロキシのタイムアウトに依存しないよう短いリクエストを繰り返し、間隔は指数バックオフで伸ばす。
 * 中断は PWA の AbortSignal の代わりにコルーチンのキャンセルで行う。
 */
const val CHAT_POLL_INITIAL_DELAY_MS = 800L
const val CHAT_POLL_MAX_DELAY_MS = 5_000L
const val CHAT_POLL_BACKOFF_FACTOR = 1.5

/** サーバー側のターンタイムアウト（180 秒）＋余裕。これを超えたらクライアントは待つのを止める。 */
const val CHAT_POLL_MAX_WAIT_MS = 240_000L

/** 応答を待ちきれなかった（サーバーのターンはまだ動いているか、履歴を取得できなかった）。 */
class ChatReplyTimeoutException(val waitedMs: Long) : Exception("No reply within ${waitedMs}ms")

/** 各ポーリングの直前に呼ばれる（経過時間に応じた「時間がかかっています」表示用）。 */
fun interface ChatPollTick {
    fun onTick(attempt: Int, elapsedMs: Long)
}

/** 進行状況が取れるたびに呼ばれる（「〇〇が△△を呼び出し中...」表示用）。 */
fun interface ChatActivityListener {
    fun onActivity(activity: ChatActivity)
}

/** id は文字列化された整数（`message_logs.id`）。数値として比較する。 */
fun isReplyAfter(message: ChatMessage, sinceId: String): Boolean {
    // お知らせはチャットの返信ではない（応答待ちの途中に届いても待ち続ける）。
    if (message.role != ChatRole.Agent || message.notification) return false
    val id = message.id.toDoubleOrNull() ?: return false
    val since = sinceId.toDoubleOrNull() ?: return false
    return id.isFinite() && since.isFinite() && id > since
}

suspend fun pollForChatReply(
    listMessages: suspend () -> List<ChatMessage>,
    sinceId: String,
    onTick: ChatPollTick? = null,
    maxWaitMs: Long = CHAT_POLL_MAX_WAIT_MS,
    sleep: suspend (Long) -> Unit = { delay(it) },
    now: () -> Long = System::currentTimeMillis,
    /** 進行状況の取得（`GET /api/client/chat/activity`）。各ポーリングで履歴の前に読む。 */
    getActivity: (suspend () -> ChatActivity)? = null,
    onActivity: ChatActivityListener? = null,
): ChatMessage {
    val startedAt = now()
    var delayMs = CHAT_POLL_INITIAL_DELAY_MS.toDouble()
    var attempt = 1
    while (true) {
        val elapsedMs = now() - startedAt
        if (elapsedMs >= maxWaitMs) throw ChatReplyTimeoutException(elapsedMs)
        onTick?.onTick(attempt, elapsedMs)
        sleep(minOf(delayMs.toLong(), maxOf(0L, maxWaitMs - elapsedMs)))
        if (getActivity != null && onActivity != null) {
            // 進行状況は表示のためだけなので、取れなくても応答待ちは続ける（古いサーバーは 404）。
            try {
                onActivity.onActivity(getActivity())
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
            }
        }
        try {
            val reply = listMessages().firstOrNull { isReplyAfter(it, sinceId) }
            if (reply != null) return reply
        } catch (e: CancellationException) {
            throw e
        } catch (e: ApiException) {
            // 一時的な通信失敗（電波が途切れた等）では諦めず、最大待機時間まで続ける。認証切れ
            // （再ログインが必要）は待っても回復しないためそのまま投げる。
            if (e.status == 401 || e.status == 403) throw e
        }
        delayMs = minOf(delayMs * CHAT_POLL_BACKOFF_FACTOR, CHAT_POLL_MAX_DELAY_MS.toDouble())
        attempt++
    }
}
