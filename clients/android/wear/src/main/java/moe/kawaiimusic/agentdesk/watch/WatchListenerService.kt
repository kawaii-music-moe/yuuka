package moe.kawaiimusic.agentdesk.watch

import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.WearableListenerService

/**
 * スマホのアプリからのメッセージを受ける（アプリが動いていなくても Google Play 開発者サービスが起こす）。
 * Data Layer は同じパッケージ名・同じ署名鍵のアプリからしか届かない。
 */
class WatchListenerService : WearableListenerService() {
    override fun onMessageReceived(event: MessageEvent) {
        when (event.path) {
            WearPaths.ALARM_RING -> decode(WatchAlarm.serializer(), event.data)?.let { WatchAlarms.start(this, it) }
            WearPaths.ALARM_STOPPED -> decode(WatchAlarmRef.serializer(), event.data)?.let { WatchAlarms.stopped(this, it.id) }
            WearPaths.STATUS -> decode(PhoneStatus.serializer(), event.data)?.let(WatchBus::setPhone)
            WearPaths.CHAT_STATUS -> decode(WatchChatStatus.serializer(), event.data)?.let { status ->
                if (status.requestId in WatchBus.awaiting) {
                    WatchBus.emit(ChatIncoming.Status(status))
                } else if (status.state == WatchChatStatus.ERROR) {
                    WatchNotifications.chatError(this, status.message ?: "送れませんでした。")
                }
            }
            WearPaths.CHAT_REPLY -> decode(WatchChatReply.serializer(), event.data)?.let { reply ->
                if (reply.requestId in WatchBus.awaiting) {
                    WatchBus.emit(ChatIncoming.Reply(reply))
                } else {
                    // 返事を待っていた画面はもう閉じられている。時計の通知で読めるようにする。
                    WatchNotifications.reply(this, reply)
                }
            }
        }
    }
}
