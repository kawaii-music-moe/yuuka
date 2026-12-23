package moe.kawaiimusic.agentdesk.watch

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** アラームの通知の「停止」「スヌーズ」。スマホのアラームへ伝え、時計の振動と画面を閉じる。 */
class AlarmActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val action = AlarmAction.entries.firstOrNull { it.intentAction == intent.action } ?: return
        // スマホへ送り終えるまでプロセスを生かしておく。
        val pending = goAsync()
        WatchAlarms.resolve(context, action) { pending.finish() }
    }

    companion object {
        private val AlarmAction.intentAction: String
            get() = when (this) {
                AlarmAction.Dismiss -> "moe.kawaiimusic.agentdesk.watch.ALARM_DISMISS"
                AlarmAction.Snooze -> "moe.kawaiimusic.agentdesk.watch.ALARM_SNOOZE"
            }

        fun pending(context: Context, action: AlarmAction): PendingIntent = PendingIntent.getBroadcast(
            context,
            action.intentAction.hashCode(),
            Intent(context, AlarmActionReceiver::class.java).setAction(action.intentAction),
            WatchNotifications.PENDING_FLAGS,
        )
    }
}
