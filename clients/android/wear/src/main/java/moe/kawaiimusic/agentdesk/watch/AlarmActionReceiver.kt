package moe.kawaiimusic.agentdesk.watch

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** アラームの通知の「停止」「スヌーズ」。スマホのアラームへ伝え、時計の振動と画面を閉じる。 */
class AlarmActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val snooze = when (intent.action) {
            ACTION_DISMISS -> false
            ACTION_SNOOZE -> true
            else -> return
        }
        // スマホへ送り終えるまでプロセスを生かしておく。
        val pending = goAsync()
        WatchAlarms.stopLocal(context, snooze) { pending.finish() }
    }

    companion object {
        const val ACTION_DISMISS = "moe.kawaiimusic.agentdesk.watch.ALARM_DISMISS"
        const val ACTION_SNOOZE = "moe.kawaiimusic.agentdesk.watch.ALARM_SNOOZE"

        fun pending(context: Context, action: String): PendingIntent = PendingIntent.getBroadcast(
            context,
            action.hashCode(),
            Intent(context, AlarmActionReceiver::class.java).setAction(action),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
    }
}
