package moe.kawaiimusic.agentdesk.watch

import com.google.android.gms.wearable.MessageEvent
import com.google.android.gms.wearable.WearableListenerService
import moe.kawaiimusic.agentdesk.wear.PhoneStatus
import moe.kawaiimusic.agentdesk.wear.WatchAlarm
import moe.kawaiimusic.agentdesk.wear.WatchAlarmRef
import moe.kawaiimusic.agentdesk.wear.WatchChatReply
import moe.kawaiimusic.agentdesk.wear.WatchChatStatus
import moe.kawaiimusic.agentdesk.wear.WearCodec
import moe.kawaiimusic.agentdesk.wear.WearPaths

/**
 * スマホのアプリからのメッセージを受ける（アプリが動いていなくても Google Play 開発者サービスが起こす）。
 * Data Layer は同じパッケージ名・同じ署名鍵のアプリからしか届かない。
 */
class WatchListenerService : WearableListenerService() {
    override fun onMessageReceived(event: MessageEvent) {
        val data = event.data
        when (event.path) {
            WearPaths.ALARM_RING -> WearCodec.decode(WatchAlarm.serializer(), data)?.let { WatchAlarms.start(this, it) }
            WearPaths.ALARM_STOPPED -> WearCodec.decode(WatchAlarmRef.serializer(), data)?.let { WatchAlarms.stopped(this, it.id) }
            WearPaths.STATUS -> WearCodec.decode(PhoneStatus.serializer(), data)?.let(WatchBus::setPhone)
            WearPaths.CHAT_STATUS -> WearCodec.decode(WatchChatStatus.serializer(), data)?.let { onChat(ChatIncoming.Status(it)) }
            WearPaths.CHAT_REPLY -> WearCodec.decode(WatchChatReply.serializer(), data)?.let { onChat(ChatIncoming.Reply(it)) }
        }
    }

    /** 待っている画面へ渡す。もう閉じられていれば、返事と失敗だけを時計の通知で読めるようにする。 */
    private fun onChat(incoming: ChatIncoming) {
        if (WatchBus.deliver(incoming)) return
        when (incoming) {
            is ChatIncoming.Reply -> WatchNotifications.reply(this, incoming.reply)
            is ChatIncoming.Status ->
                if (incoming.status.state == WatchChatStatus.ERROR) {
                    WatchNotifications.error(this, incoming.status.failureMessage)
                }
        }
    }
}
