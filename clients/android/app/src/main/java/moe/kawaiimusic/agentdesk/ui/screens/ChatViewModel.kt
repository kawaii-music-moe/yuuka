package moe.kawaiimusic.agentdesk.ui.screens

import android.content.ContentResolver
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ChatActivity
import moe.kawaiimusic.agentdesk.data.ChatActivityListener
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatFile
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatPollTick
import moe.kawaiimusic.agentdesk.data.ChatReplyTimeoutException
import moe.kawaiimusic.agentdesk.data.ChatReplyTo
import moe.kawaiimusic.agentdesk.data.ChatRole
import moe.kawaiimusic.agentdesk.device.ChatSignals
import moe.kawaiimusic.agentdesk.util.ChatReadStore
import moe.kawaiimusic.agentdesk.util.ChatUpload
import moe.kawaiimusic.agentdesk.util.LocalFile
import moe.kawaiimusic.agentdesk.util.advanceReadId
import moe.kawaiimusic.agentdesk.util.firstUnreadMessage
import moe.kawaiimusic.agentdesk.util.chatAttachmentError
import moe.kawaiimusic.agentdesk.util.chatAttachmentSizeError
import moe.kawaiimusic.agentdesk.util.prepareChatUpload
import moe.kawaiimusic.agentdesk.util.quoteOf
import moe.kawaiimusic.agentdesk.util.toChatAttachment
import moe.kawaiimusic.agentdesk.voice.ChatReplySpeaker
import moe.kawaiimusic.agentdesk.voice.HandsFreeEvent
import moe.kawaiimusic.agentdesk.voice.HandsFreePhase
import moe.kawaiimusic.agentdesk.voice.SpeechInput
import java.time.Duration
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime

/** この時間を超えても応答が届かなければ「時間がかかっています」を表示する。 */
const val SLOW_HINT_AFTER_MS = 20_000L

/** 送信が同期的に拒否された（サーバーに保存されていない）ので、発言を取り消して入力欄へ戻す状態。 */
private val RESTORE_STATUSES = setOf(400, 409, 413, 429)

private const val LOAD_FAILED_MESSAGE = "チャット履歴を取得できません。"

/**
 * チャット画面（clients/pwa/src/pages/ChatPage.vue・ChatComposer.vue）のロジック。画面回転や画面遷移をまたいでも
 * 応答待ちを継続できるよう ViewModel に置く。本文か添付のどちらかがあれば送信できる。
 * 本文も添付も無いときは送信の代わりにマイクを出し、話した内容を文字起こしして、そのままチャットとして送る。
 *
 * チャット欄は今日（端末のローカル暦日）の発言だけを出し、毎日 0 時に空にする（過去の日は「過去の会話」で読む）。
 *
 * エージェントごとに作り、ほかのエージェントへ切り替えた後も残る（応答待ちを続ける）。
 *
 * @param agentId このチャットの相手。
 * @param gateway [agentId] に固定したもの（選択中のエージェントに追従するものを渡すと、切り替えた先の会話が混ざる）。
 */
class ChatViewModel(
    private val agentId: String,
    private val gateway: AgentGateway,
    private val resolver: ContentResolver,
    private val speech: SpeechInput,
    private val readStore: ChatReadStore,
    private val replySpeaker: ChatReplySpeaker,
) : ViewModel() {
    val messages = mutableStateListOf<ChatMessage>()
    var draft by mutableStateOf("")

    /** 送信待ちの添付（入力欄の上にサムネイルで並べる）。 */
    val pendingFiles = mutableStateListOf<ChatUpload>()

    /** 選んだ画像を縮小している間（送る大きさが決まるまで、追加と送信を止める）。 */
    var attaching by mutableStateOf(false)
        private set

    /** 添付を追加できなかったときの案内（入力欄の上に出す）。 */
    var composerError by mutableStateOf("")
        private set
    var loading by mutableStateOf(true)
        private set
    var sending by mutableStateOf(false)
        private set
    var slow by mutableStateOf(false)
        private set

    /** 停止ボタンを押してから、取り消しが届くまで。 */
    var stopping by mutableStateOf(false)
        private set

    /** 直前に送った内容（取り消したら入力欄へ戻し、直して送り直せるようにする）。 */
    private class Sent(val content: String, val files: List<ChatUpload>, val replyTo: ChatReplyTo?)

    private var lastSent: Sent? = null

    /** 返信先（発言を左へスワイプして選ぶ）。入力欄の上に出す。 */
    var replyTo by mutableStateOf<ChatReplyTo?>(null)
        private set

    /** 返信先を選んだ合図（値が変わるたびに UI が入力欄へフォーカスする）。 */
    var replySignal by mutableIntStateOf(0)
        private set

    /** 応答待ちの進行状況（「〇〇が入力中...」「〇〇が△△を呼び出し中...」）。まだ取れていなければ null。 */
    var activity by mutableStateOf<ChatActivity?>(null)
        private set
    var error by mutableStateOf("")
        private set

    /** スクロールを最新へ合わせる合図（値が変わるたびに UI がスクロールする）。 */
    var scrollSignal by mutableIntStateOf(0)
        private set

    /**
     * 開いたとき（読み込み直後）に画面の上端へ合わせる、未読の先頭の発言 id。UI が合わせ終えたら
     * [unreadShown] で消す。未読が無ければ null（今までどおり最新へ）。
     */
    var unreadAnchorId by mutableStateOf<String?>(null)
        private set

    /** どこまで読んだか（このエージェントで最後に表示しきった発言の id）。 */
    private var readId: Long? = readStore.load()

    val canSend: Boolean get() = draft.isNotBlank() || pendingFiles.isNotEmpty()

    /** 音声入力が使えるか（使えなければマイクを出さない）。 */
    val canListen: Boolean = speech.available()

    /** 聞き取り中か（話している途中の文字を入力欄に出す）。 */
    var listening by mutableStateOf(false)
        private set

    private var pending: Job? = null
    private var listenJob: Job? = null
    private var loadJob: Job? = null
    private var attachJob: Job? = null

    /** いま表示している日（この日の発言だけを出す）。 */
    private var day: LocalDate = LocalDate.now()

    init {
        load()
        // 0 時を過ぎたら空にする（画面を開いたままでも）。端末が眠っていて遅れた分は、画面に戻ったとき
        // （[refreshIfNewDay]）に取り直す。
        viewModelScope.launch {
            while (true) {
                val now = LocalDateTime.now()
                val nextMidnight = now.toLocalDate().plusDays(1).atStartOfDay()
                delay(Duration.between(now, nextMidnight).toMillis() + 1_000)
                refreshIfNewDay()
            }
        }
        // このエージェントのお知らせが届いたら、チャット履歴に残ったお知らせを出す。どのエージェントの分か分からない
        // もの（ID が空）は、取り逃がさないよう自分の履歴を読み直す（自分の会話しか読まないので混ざらない）。
        viewModelScope.launch {
            ChatSignals.noticeArrived.collect { botId -> if (botId == agentId || botId.isEmpty()) syncToday() }
        }
    }

    /**
     * 日付が変わっていたら、今日の発言だけを読み直す（チャット欄を空にする）。応答待ちの間は待ち終えてから
     * （0 時をまたいだ応答も一度は表示してから）切り替える。入力中の文字と添付はそのまま残す。
     */
    fun refreshIfNewDay() {
        if (LocalDate.now() == day || sending || loading) return
        load()
    }

    /** 応答待ち・読み込み中に届いたお知らせ（終わってから取り直す）。 */
    private var noticeWhileBusy = false

    /**
     * 今日の発言を取り直す（お知らせが届いたとき）。応答待ち・読み込み中は、表示中の発言を差し替えると待ちと
     * 食い違うので、終わってから取り直す。
     */
    private fun syncToday() {
        if (sending || loading) {
            noticeWhileBusy = true
            return
        }
        viewModelScope.launch {
            try {
                val today = gateway.listChatMessages(day.toString())
                if (sending || loading) {
                    noticeWhileBusy = true
                    return@launch
                }
                messages.clear()
                messages.addAll(today)
                // 開いたときの読み込みに失敗していても、ここで取れた（送信の失敗の案内は残す）。
                if (error == LOAD_FAILED_MESSAGE) error = ""
                scrollSignal++
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // 取り直せなくても、次に画面を開いたときに出る。
            }
        }
    }

    /** 待ち・読み込みの間に届いたお知らせがあれば、ここで取り直す。 */
    private fun syncIfNoticedWhileBusy() {
        if (!noticeWhileBusy || sending || loading) return
        noticeWhileBusy = false
        syncToday()
    }

    private fun load() {
        loadJob?.cancel()
        day = LocalDate.now()
        loading = true
        error = ""
        loadJob = viewModelScope.launch {
            try {
                val today = gateway.listChatMessages(day.toString())
                messages.clear()
                messages.addAll(today)
                unreadAnchorId = firstUnreadMessage(today, readId)?.id
                scrollSignal++
                // 直近が自分の発言のままなら、応答待ち（サーバーはバックグラウンドで生成中）の可能性がある。
                // アプリを開き直しても待ちを再開する（後から届いたお知らせは返信ではないので飛ばして見る）。
                val last = messages.lastOrNull { !it.notification }
                if (last?.role == ChatRole.User) {
                    pending = viewModelScope.launch {
                        runCatching { awaitReply { tick, onActivity -> gateway.waitForChatReply(last.id, tick, onActivity) } }
                            .onFailure { if (it is CancellationException) throw it }
                    }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                error = LOAD_FAILED_MESSAGE
            } finally {
                loading = false
                syncIfNoticedWhileBusy()
            }
        }
    }

    fun startReply(message: ChatMessage) {
        replyTo = quoteOf(message)
        replySignal++
    }

    fun cancelReply() {
        replyTo = null
    }

    /** 未読の先頭へ合わせ終えた。 */
    fun unreadShown() {
        unreadAnchorId = null
    }

    /**
     * 下端まで画面に出た発言を読んだことにする（画面を見ている間に UI から呼ぶ）。
     * 未読の先頭へ合わせる前（読み込み直後に一瞬最新が見える間）は数えない。
     */
    fun markRead(seenIds: List<String>) {
        if (unreadAnchorId != null) return
        val next = advanceReadId(readId, seenIds) ?: return
        if (next == readId) return
        readId = next
        readStore.save(next)
    }

    /** 添付を加える（形式・件数を確かめ、画像を縮小してから、送る大きさの合計を確かめる）。 */
    fun addFiles(files: List<LocalFile>) {
        if (files.isEmpty() || attaching) return
        composerError = chatAttachmentError(pendingFiles.size, files.map { it.mimeType }).orEmpty()
        if (composerError.isNotEmpty()) return
        attaching = true
        attachJob = viewModelScope.launch {
            try {
                val uploads = withContext(Dispatchers.IO) { files.map { prepareChatUpload(resolver, it) } }
                val message = chatAttachmentSizeError((pendingFiles + uploads).map { it.size })
                if (message == null) pendingFiles.addAll(uploads) else composerError = message
            } finally {
                attaching = false
            }
        }
    }

    fun removeFile(upload: ChatUpload) {
        pendingFiles.remove(upload)
        composerError = ""
    }

    /** 応答待ちの共通処理（送信直後・再開の両方）。待機中は入力を無効化しタイピング表示を出す。 */
    private suspend fun awaitReply(wait: suspend (ChatPollTick, ChatActivityListener) -> ChatMessage) {
        sending = true
        slow = false
        activity = null
        try {
            val reply = wait({ _, elapsedMs -> slow = elapsedMs >= SLOW_HINT_AFTER_MS }, { activity = it })
            messages.add(reply)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            error = describeError(e)
            throw e
        } finally {
            sending = false
            stopping = false
            lastSent = null
            slow = false
            activity = null
            scrollSignal++
            syncIfNoticedWhileBusy()
        }
        // 応答を待つ間に 0 時を過ぎていたら、ここで今日の分へ切り替える。
        refreshIfNewDay()
    }

    /**
     * マイクのボタン（RECORD_AUDIO を許可済みのときに呼ぶ）。聞き取りを始め、聞き終えたらそのまま送る。
     * 聞き取り中にもう一度押すと、そこまでの文字で送る。
     */
    fun onMic() {
        if (listening) {
            speech.finish()
            return
        }
        // ハンズフリーで読み上げている間に押したら、読み上げを止めて次を聞く。
        if (handsFree.phase == HandsFreePhase.Speaking) {
            handsFree.skipSpeaking()
            return
        }
        if (sending || !canListen) return
        composerError = ""
        listening = true
        listenJob = viewModelScope.launch {
            try {
                val text = speech.listenOnce { draft = it }
                listening = false
                draft = text
                // 話している間に選んだ添付も一緒に送る。
                attachJob?.join()
                if (text.isNotBlank()) send()
            } catch (e: CancellationException) {
                draft = ""
                throw e
            } catch (e: Exception) {
                draft = ""
                composerError = e.message ?: "音声を聞き取れませんでした。"
            } finally {
                listening = false
                listenJob = null
            }
        }
    }

    /** マイクを許可してもらえなかったとき。 */
    fun onMicDenied(message: String) {
        composerError = message
    }

    /** 写真を撮れなかったとき（カメラのアプリが無いなど）。 */
    fun onCameraError(message: String) {
        composerError = message
    }

    /** マイクの長押しで入るハンズフリーモード（ChatHandsFree.kt）。 */
    val handsFree = ChatHandsFree(
        scope = viewModelScope,
        listen = ::listenForHandsFree,
        sendAndWait = ::sendAndWait,
        speaker = replySpeaker,
        onError = { composerError = it },
    )

    /** ハンズフリーを始める（マイクの長押し・RECORD_AUDIO を許可済みのときに呼ぶ）。 */
    fun startHandsFree() {
        if (sending || listening || !canListen) return
        composerError = ""
        handsFree.start()
    }

    private suspend fun listenForHandsFree(): String {
        listening = true
        try {
            return speech.listenOnce { draft = it }.also { draft = "" }
        } catch (e: Exception) {
            draft = ""
            throw e
        } finally {
            listening = false
        }
    }

    /** 送って返事を待つ（ハンズフリー）。返事が届かなかった（失敗・取り消し）ら null。 */
    private suspend fun sendAndWait(text: String): String? {
        if (sending) return null
        attachJob?.join()
        val before = messages.lastOrNull()?.id
        draft = text
        send()
        pending?.join()
        return messages.lastOrNull()?.takeIf { it.role == ChatRole.Agent && it.id != before }?.content
    }

    /** 画面を離れたら、聞き取り・ハンズフリーを止める（途中の文字は送らない）。 */
    fun stopListening() {
        handsFree.stop(HandsFreeEvent.Leave)
        listenJob?.cancel()
    }

    override fun onCleared() {
        replySpeaker.shutdown()
    }

    fun send() {
        val content = draft.trim()
        val files = pendingFiles.toList()
        // 聞き取り中は、聞き終えてから送る（Enter で途中の文字を送らない）。
        if ((content.isEmpty() && files.isEmpty()) || sending || listening || attaching) return
        draft = ""
        pendingFiles.clear()
        composerError = ""
        error = ""
        val quote = replyTo
        replyTo = null
        lastSent = Sent(content, files, quote)
        // 送信中の自分の発言は、添付をこの端末のファイルのまま表示しておく。
        val local = ChatMessage(
            id = "local-${System.currentTimeMillis()}",
            role = ChatRole.User,
            content = content,
            createdAt = Instant.now().toString(),
            files = files.mapIndexed { index, upload ->
                ChatFile("local-$index", upload.file.name, upload.file.mimeType, upload.file.uri.toString())
            },
            replyTo = quote,
        )
        messages.add(local)
        scrollSignal++
        pending?.cancel()
        pending = viewModelScope.launch {
            try {
                val attachments = withContext(Dispatchers.IO) { files.map { toChatAttachment(resolver, it) } }
                awaitReply { tick, onActivity ->
                    gateway.sendChatMessage(content, attachments, tick, onActivity, replyToId = quote?.id) { messageId ->
                        // 仮の id を保存された id に置き換え、自分の発言にもすぐ返信できるようにする。
                        val index = messages.indexOfFirst { it.id == local.id }
                        if (index >= 0) messages[index] = local.copy(id = messageId)
                    }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                // 同期的に拒否された（サーバーに保存されていない）発言・読み込めなかった添付は、取り消して入力欄へ戻し、
                // そのまま再送できるようにする。
                val unreadable = e !is ApiException && e !is ChatReplyTimeoutException
                if (unreadable || (e is ApiException && e.status in RESTORE_STATUSES)) {
                    messages.remove(local)
                    draft = content
                    pendingFiles.clear()
                    pendingFiles.addAll(files)
                    replyTo = quote
                    if (unreadable) {
                        error = "添付ファイルを読み込めませんでした。"
                    } else if (e is ApiException && e.status == 413) {
                        error = "添付ファイルが大きすぎます。"
                    }
                }
            }
        }
    }

    /**
     * 応答待ちのターンを取り消す（間違えて送ったとき・入力欄の停止ボタン）。サーバーは取り消した旨の通知を返すので、
     * 応答待ちはそれを受け取って終わる。送った直後（サーバーが受け付ける前）は取り消す対象がまだ無いので、少し待って何度か試す。
     */
    fun stop() {
        if (!sending || stopping) return
        stopping = true
        error = ""
        val sent = lastSent
        viewModelScope.launch {
            try {
                repeat(5) {
                    if (!sending) return@launch
                    if (gateway.cancelChatTurn()) {
                        // 送った内容を入力欄へ戻す（開き直して再開した応答待ちは、戻すものが無い）。
                        if (sent != null && draft.isEmpty() && pendingFiles.isEmpty()) {
                            draft = sent.content
                            pendingFiles.addAll(sent.files)
                            replyTo = sent.replyTo
                        }
                        lastSent = null
                        return@launch
                    }
                    delay(700)
                }
                if (sending) error = "送信を取り消せませんでした。"
                stopping = false
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                error = "送信を取り消せませんでした。"
                stopping = false
            }
        }
    }

    companion object {
        fun describeError(cause: Throwable): String = describeChatError(
            cause,
            timeout = "エージェントの応答を待ちきれませんでした。しばらくしてから、画面を開き直して履歴を確認してください。",
        )
    }
}
