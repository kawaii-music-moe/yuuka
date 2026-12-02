package moe.kawaiimusic.agentdesk.alarm

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import androidx.core.content.ContextCompat

/** AlarmManager からの「時間になった」を受けて、鳴動サービスを起こす。 */
class AlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ACTION_RING) return
        val id = intent.getLongExtra(EXTRA_ID, -1L).takeIf { it >= 0 } ?: return
        // setAlarmClock の発火時は、バックグラウンドからでも前景サービスを始められる。
        ContextCompat.startForegroundService(context, AlarmRingService.ringIntent(context, id))
    }

    companion object {
        const val ACTION_RING = "moe.kawaiimusic.agentdesk.alarm.RING"
        const val EXTRA_ID = "alarmId"
    }
}
