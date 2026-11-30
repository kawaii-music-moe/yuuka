package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatPollTick
import moe.kawaiimusic.agentdesk.data.ChatReplyTimeoutException
import moe.kawaiimusic.agentdesk.data.ChatRole
import java.time.Instant

/** この時間を超えても応答が届かなければ「時間がかかっています」を表示する。 */
const val SLOW_HINT_AFTER_MS = 20_000L

private val REJECT_STATUSES = setOf(400, 409, 429)

/** PWA の ChatPage のロジック。画面回転や画面遷移をまたいでも応答待ちを継続できるよう ViewModel に置く。 */
class ChatViewModel(private val gateway: AgentGateway) : ViewModel() {
    val messages = mutableStateListOf<ChatMessage>()
    var draft by mutableStateOf("")
    var loading by mutableStateOf(true)
        private set
    var sending by mutableStateOf(false)
        private set
    var slow by mutableStateOf(false)
        private set
    var error by mutableStateOf("")
        private set

    /** スクロールを最新へ合わせる合図（値が変わるたびに UI がスクロールする）。 */
    var scrollSignal by mutableStateOf(0)
        private set

    private var pending: Job? = null

    init {
        load()
    }

    private fun load() {
        viewModelScope.launch {
            try {
                messages.clear()
                messages.addAll(gateway.listChatMessages())
                scrollSignal++
                // 直近が自分の発言のままなら、応答待ち（サーバーはバックグラウンドで生成中）の可能性がある。
                // アプリを開き直しても待ちを再開する。
                val last = messages.lastOrNull()
                if (last?.role == ChatRole.User) {
                    pending = viewModelScope.launch {
                        runCatching { awaitReply { tick -> gateway.waitForChatReply(last.id, tick) } }
                            .onFailure { if (it is CancellationException) throw it }
                    }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                error = "チャット履歴を取得できません。"
            } finally {
                loading = false
            }
        }
    }

    /** 応答待ちの共通処理（送信直後・再開の両方）。待機中は入力を無効化しタイピング表示を出す。 */
    private suspend fun awaitReply(wait: suspend (ChatPollTick) -> ChatMessage) {
        sending = true
        slow = false
        try {
            val reply = wait { _, elapsedMs -> slow = elapsedMs >= SLOW_HINT_AFTER_MS }
            messages.add(reply)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = describeError(e)
            throw e
        } finally {
            sending = false
            slow = false
            scrollSignal++
        }
    }

    fun send() {
        val content = draft.trim()
        if (content.isEmpty() || sending) return
        draft = ""
        error = ""
        val local = ChatMessage(id = "local-${System.currentTimeMillis()}", role = ChatRole.User, content = content, createdAt = Instant.now().toString())
        messages.add(local)
        scrollSignal++
        pending?.cancel()
        pending = viewModelScope.launch {
            try {
                awaitReply { tick -> gateway.sendChatMessage(content, tick) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // 同期的に拒否された（サーバーに保存されていない）発言は取り消して下書きへ戻し、そのまま再送できるようにする。
                if (e is ApiException && e.status in REJECT_STATUSES) {
                    messages.remove(local)
                    draft = content
                }
            }
        }
    }

    companion object {
        fun describeError(cause: Throwable): String = when {
            // 同期的な事前チェックの拒否（キー未設定 400 / 処理中 409 / レート制限 429）はサーバーの案内文をそのまま出す。
            cause is ApiException && cause.serverMessage != null && cause.status in REJECT_STATUSES -> cause.serverMessage
            cause is ChatReplyTimeoutException -> "エージェントの応答を待ちきれませんでした。しばらくしてから、画面を開き直して履歴を確認してください。"
            cause is ApiException && cause.status == 401 -> "ログインの有効期限が切れました。ログインし直してください。"
            else -> "メッセージを送信できませんでした。"
        }
    }
}
