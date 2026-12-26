package moe.kawaiimusic.agentdesk.wear

import android.content.Context
import android.content.pm.ServiceInfo
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.work.CoroutineWorker
import androidx.work.Data
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import moe.kawaiimusic.agentdesk.R
import moe.kawaiimusic.agentdesk.appContainer
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatReplyTimeoutException
import moe.kawaiimusic.agentdesk.data.HttpAgentGateway
import moe.kawaiimusic.agentdesk.device.AppNotifications
import moe.kawaiimusic.agentdesk.device.ChatSignals
import moe.kawaiimusic.agentdesk.device.WatchReplies
import moe.kawaiimusic.agentdesk.voice.speakableText
import moe.kawaiimusic.agentdesk.voice.speechSentences

/**
 * 時計から頼まれた指示を、選択中のエージェントのチャットへ送り、返事を待つ（数十秒〜数分かかる）。
 *
 * - 受け付けたら時計へ [WatchChatStatus.ACCEPTED]、送れなければ [WatchChatStatus.ERROR]（案内文つき）を返す。
 * - 返事は時計へ返す（時計が表示し、設定がオンなら読み上げる）。
 * - 前の版の時計が [WatchChatMode.NOTIFY] で頼んだものは、スマホに通知する（Wear OS がその通知を時計にも転送する）。
 *
 * 同じ返事はサーバーのイベントとしても届くので、二重に知らせないよう [WatchReplies] に受け持ちを伝える。
 *
 * 途中で止められて再実行されたときに同じ指示を二重に送らないよう、受け付けられた `sinceId` と送った相手を覚えておき、
 * 再実行では返事を待つところから続ける。
 */
class WatchChatWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    private val container get() = applicationContext.appContainer
    private val prefs = context.getSharedPreferences("watch_chat", Context.MODE_PRIVATE)

    override suspend fun doWork(): Result {
        val nodeId = inputData.getString(KEY_NODE) ?: return Result.failure()
        val request = inputData.getString(KEY_REQUEST)
            ?.let { WearCodec.decodeText(WatchChatRequest.serializer(), it) }
            ?: return Result.failure()
        val failure = relay(nodeId, request)
        // 再実行のための記録は、返事を知らせ終えてから消す（先に消すと、その間に止められたときに指示をもう一度送ってしまう）。
        prefs.edit().remove(request.requestId).remove(agentKey(request.requestId)).apply()
        if (failure != null) {
            WatchLink.chatStatus(applicationContext, nodeId, WatchChatStatus(request.requestId, WatchChatStatus.ERROR, failure))
        }
        return Result.success()
    }

    /** 指示を送り、返事を待って知らせる。できなければ、時計に出す案内文を返す。 */
    private suspend fun relay(nodeId: String, request: WatchChatRequest): String? {
        if (container.tokenStore.get() == null) return "スマホの Yuuka アプリでログインしてください。"
        val store = container.agentStore
        // 一覧が取れなくても、覚えている選択で送ってみる。
        store.refreshIfUnknown(container.api)
        // 再実行では、その間に選択が変わっていても、送った相手の返事を待つ。
        val agentId = prefs.getString(agentKey(request.requestId), null) ?: store.selectedId
        if (agentId.isEmpty()) return "使えるエージェントがありません。スマホのアプリを確認してください。"
        val agentName = store.agents.firstOrNull { it.id == agentId }?.name ?: "エージェント"
        val gateway = HttpAgentGateway(container.api) { agentId }

        val resumedSinceId = prefs.getString(request.requestId, null)
        val sinceId = resumedSinceId ?: try {
            gateway.postChatMessage(request.text).sinceId
        } catch (e: ApiException) {
            return e.serverMessage ?: if (e.status == null) "サーバーにつながりません。" else "送れませんでした（${e.status}）。"
        }
        prefs.edit().putString(request.requestId, sinceId).putString(agentKey(request.requestId), agentId).apply()

        // ここから先は、この作業が返事を知らせる。
        WatchReplies.start(request.requestId, agentId)
        var announced: String? = null
        try {
            if (resumedSinceId == null) {
                WatchLink.chatStatus(applicationContext, nodeId, WatchChatStatus(request.requestId, WatchChatStatus.ACCEPTED))
                // 開いているチャット画面に、時計から送った発言を出す。
                ChatSignals.emitNotice(agentId)
            }
            val reply = gateway.waitForChatReply(sinceId).content
            ChatSignals.emitNotice(agentId)
            announce(nodeId, request, agentId, agentName, reply)
            announced = reply
            return null
        } catch (_: ChatReplyTimeoutException) {
            return "時間内に返事が届きませんでした。スマホのチャットで確認してください。"
        } catch (e: ApiException) {
            return e.serverMessage ?: "返事を受け取れませんでした。スマホのチャットで確認してください。"
        } finally {
            // 待ちきれなかった・途中で止められたときも、届いていた返事を知らせずに終わらない。
            WatchReplies.finish(request.requestId, announced).forEach { AppNotifications.reply(applicationContext, agentId, agentName, it) }
        }
    }

    /**
     * 返事を知らせる。時計へ返し（時計が表示し、設定がオンなら読み上げる）、スマホには通知しない。
     * 前の版の時計の [WatchChatMode.NOTIFY] では、利用者が時計から頼んだ返事なので、設定の「返信を通知」がオフでも、アプリを開いていてもスマホに通知する。
     */
    private suspend fun announce(nodeId: String, request: WatchChatRequest, agentId: String, agentName: String, content: String) {
        if (request.mode == WatchChatMode.CONVERSATION) {
            val payload = WatchChatReply(
                requestId = request.requestId,
                agentName = agentName,
                text = content.take(MAX_TEXT_CHARS),
                speech = speechSentences(content).joinToString("").take(MAX_SPEECH_CHARS),
            )
            // 時計に届けられなかった（離れた・電源が切れた）ときは、スマホの通知で読めるようにする。
            if (WatchLink.send(applicationContext, nodeId, WearPaths.CHAT_REPLY, WearCodec.encode(WatchChatReply.serializer(), payload))) return
        }
        AppNotifications.reply(applicationContext, agentId, agentName, speakableText(content).take(MAX_PREVIEW_CHARS))
    }

    /** Android 11 以前で急ぎの作業を前景サービスとして動かすときの表示。 */
    override suspend fun getForegroundInfo(): ForegroundInfo {
        AppNotifications.ensureChannels(applicationContext)
        val notification = NotificationCompat.Builder(applicationContext, AppNotifications.CHANNEL_WATCH)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle("時計からの指示を送っています")
            .setPriority(NotificationCompat.PRIORITY_MIN)
            .setOngoing(true)
            .build()
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ForegroundInfo(AppNotifications.ID_WATCH_RELAY, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC)
        } else {
            ForegroundInfo(AppNotifications.ID_WATCH_RELAY, notification)
        }
    }

    companion object {
        /** Data Layer のメッセージは 100KB ほどまで。表示も読み上げも時計では長すぎない量に切る。 */
        private const val MAX_TEXT_CHARS = 6_000
        private const val MAX_SPEECH_CHARS = 3_000
        private const val MAX_PREVIEW_CHARS = 400

        /** 指示を送った相手を覚えておくキー（`sinceId` のキーは `requestId` そのもの）。 */
        private fun agentKey(requestId: String) = "$requestId/agent"

        /** 時計からの指示を受け付ける（同じ `requestId` の二重送信は 1 回にまとめる）。長すぎて受け付けられなければ false。 */
        fun enqueue(context: Context, nodeId: String, request: WatchChatRequest): Boolean {
            val input = watchChatInput(nodeId, request) ?: return false
            val work = OneTimeWorkRequestBuilder<WatchChatWorker>()
                .setInputData(input)
                .setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork("watch-chat-${request.requestId}", ExistingWorkPolicy.KEEP, work)
            return true
        }
    }
}

private const val KEY_NODE = "nodeId"
private const val KEY_REQUEST = "request"

/** 指示の本文に使えるバイト数。WorkManager の入力の上限から、時計の ID や項目名の分を引いたもの（日本語で約 3,000 文字）。 */
private const val MAX_REQUEST_BYTES = Data.MAX_DATA_BYTES - 1_000

/** WorkManager に渡す入力。上限（[Data.MAX_DATA_BYTES]）を超えると例外になるので、入りきらない指示なら null を返す。 */
internal fun watchChatInput(nodeId: String, request: WatchChatRequest): Data? {
    val json = WearCodec.encodeText(WatchChatRequest.serializer(), request)
    return if (storedBytes(json) <= MAX_REQUEST_BYTES) workDataOf(KEY_NODE to nodeId, KEY_REQUEST to json) else null
}

/** WorkManager が保存するときのバイト数（`DataOutputStream.writeUTF` と同じ数え方で、絵文字は UTF-8 より大きい）。 */
private fun storedBytes(text: String): Int = text.length + text.count { it > '\u007f' } + text.count { it > '\u07ff' }
