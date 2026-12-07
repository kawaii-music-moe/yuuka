package moe.kawaiimusic.agentdesk.wear

import android.content.Context
import android.content.pm.ServiceInfo
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.ForegroundInfo
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.OutOfQuotaPolicy
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import kotlinx.coroutines.CancellationException
import moe.kawaiimusic.agentdesk.AgentDeskApplication
import moe.kawaiimusic.agentdesk.R
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatReplyTimeoutException
import moe.kawaiimusic.agentdesk.data.ChatSendAccepted
import moe.kawaiimusic.agentdesk.data.ChatSendInput
import moe.kawaiimusic.agentdesk.data.HttpAgentGateway
import moe.kawaiimusic.agentdesk.data.withAgent
import moe.kawaiimusic.agentdesk.device.AppNotifications
import moe.kawaiimusic.agentdesk.device.ChatSignals
import moe.kawaiimusic.agentdesk.voice.speakableText
import moe.kawaiimusic.agentdesk.voice.speechSentences

/**
 * 時計から頼まれた指示を、選択中のエージェントのチャットへ送り、返事を待つ（数十秒〜数分かかる）。
 *
 * - 受け付けたら時計へ [WatchChatStatus.ACCEPTED]、送れなければ [WatchChatStatus.ERROR]（案内文つき）を返す。
 * - 通知モード: 返事が届いたらスマホに通知する（Wear OS がその通知を時計にも転送する）。
 * - 会話モード: 返事を時計へ返す（時計が表示して読み上げる）。
 *
 * 途中で止められて再実行されたときに同じ指示を二重に送らないよう、受け付けられた `sinceId` を覚えておき、
 * 再実行では返事を待つところから続ける。
 */
class WatchChatWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    private val container get() = (applicationContext as AgentDeskApplication).container
    private val prefs = context.getSharedPreferences("watch_chat", Context.MODE_PRIVATE)

    override suspend fun doWork(): Result {
        val nodeId = inputData.getString(KEY_NODE) ?: return Result.failure()
        val request = inputData.getString(KEY_REQUEST)
            ?.let { WatchLink.decode(WatchChatRequest.serializer(), it.toByteArray(Charsets.UTF_8)) }
            ?: return Result.failure()

        suspend fun fail(message: String): Result {
            prefs.edit().remove(request.requestId).apply()
            sendStatus(nodeId, WatchChatStatus(request.requestId, WatchChatStatus.ERROR, message))
            return Result.success()
        }

        if (container.tokenStore.get() == null) return fail("スマホの Yuuka アプリでログインしてください。")
        val store = container.agentStore
        if (store.selected == null) {
            try {
                store.refresh(container.api)
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                // 一覧が取れなくても、覚えている選択で送ってみる。
            }
        }
        val agentId = store.selectedId
        if (agentId.isEmpty()) return fail("使えるエージェントがありません。スマホのアプリを確認してください。")
        val agentName = store.selected?.name ?: "エージェント"

        var sinceId = prefs.getString(request.requestId, null)
        if (sinceId == null) {
            val accepted = try {
                container.api.send<ChatSendInput, ChatSendAccepted>(
                    "POST",
                    withAgent("/api/client/chat/messages", agentId),
                    ChatSendInput(request.text),
                )
            } catch (e: CancellationException) {
                throw e
            } catch (e: ApiException) {
                return fail(e.serverMessage ?: if (e.status == null) "サーバーにつながりません。" else "送れませんでした（${e.status}）。")
            }
            sinceId = accepted.sinceId
            prefs.edit().putString(request.requestId, sinceId).apply()
            sendStatus(nodeId, WatchChatStatus(request.requestId, WatchChatStatus.ACCEPTED))
            // 開いているチャット画面に、時計から送った発言を出す。
            ChatSignals.emitNotice(agentId)
        }

        val reply = try {
            HttpAgentGateway(container.api) { agentId }.waitForChatReply(sinceId)
        } catch (e: CancellationException) {
            throw e
        } catch (_: ChatReplyTimeoutException) {
            return fail("時間内に返事が届きませんでした。スマホのチャットで確認してください。")
        } catch (e: ApiException) {
            return fail(e.serverMessage ?: "返事を受け取れませんでした。スマホのチャットで確認してください。")
        }
        prefs.edit().remove(request.requestId).apply()
        ChatSignals.emitNotice(agentId)

        if (request.mode == WatchChatMode.CONVERSATION) {
            val payload = WatchChatReply(
                requestId = request.requestId,
                agentName = agentName,
                text = reply.content.take(MAX_TEXT_CHARS),
                speech = speechSentences(reply.content).joinToString("").take(MAX_SPEECH_CHARS),
            )
            val delivered = WatchLink.send(applicationContext, nodeId, WearPaths.CHAT_REPLY, WatchLink.encode(WatchChatReply.serializer(), payload))
            // 時計に届けられなかった（離れた・電源が切れた）ときは、スマホの通知で読めるようにする。
            if (delivered) return Result.success()
        }
        AppNotifications.reply(applicationContext, agentId, agentName, speakableText(reply.content).take(MAX_PREVIEW_CHARS))
        return Result.success()
    }

    private suspend fun sendStatus(nodeId: String, status: WatchChatStatus) {
        WatchLink.send(applicationContext, nodeId, WearPaths.CHAT_STATUS, WatchLink.encode(WatchChatStatus.serializer(), status))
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
        private const val KEY_NODE = "nodeId"
        private const val KEY_REQUEST = "request"

        /** Data Layer のメッセージは 100KB ほどまで。表示も読み上げも時計では長すぎない量に切る。 */
        private const val MAX_TEXT_CHARS = 6_000
        private const val MAX_SPEECH_CHARS = 3_000
        private const val MAX_PREVIEW_CHARS = 400

        /** 時計からの指示を受け付ける（同じ `requestId` の二重送信は 1 回にまとめる）。 */
        fun enqueue(context: Context, nodeId: String, request: WatchChatRequest) {
            val json = String(WatchLink.encode(WatchChatRequest.serializer(), request), Charsets.UTF_8)
            val work = OneTimeWorkRequestBuilder<WatchChatWorker>()
                .setInputData(workDataOf(KEY_NODE to nodeId, KEY_REQUEST to json))
                .setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST)
                .build()
            WorkManager.getInstance(context).enqueueUniqueWork("watch-chat-${request.requestId}", ExistingWorkPolicy.KEEP, work)
        }
    }
}
