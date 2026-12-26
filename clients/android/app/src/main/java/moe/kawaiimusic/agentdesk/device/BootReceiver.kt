package moe.kawaiimusic.agentdesk.device

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import moe.kawaiimusic.agentdesk.alarm.AlarmStore

/**
 * 再起動・アプリの更新・時刻やタイムゾーンの変更のあとに、アラームを登録し直す。アプリの更新のあとは FCM にも登録し直す
 * （AlarmManager の予約は再起動で消え、時刻の変更でずれるため）。
 */
class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.action) {
            Intent.ACTION_BOOT_COMPLETED,
            Intent.ACTION_MY_PACKAGE_REPLACED,
            -> {
                AlarmStore.get(context).rescheduleAll()
                // FCM の登録は再起動しても残る。アプリの更新のあとは、許可している機能などを登録し直す。
                if (intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) PushRegistration.refresh(context)
            }
            Intent.ACTION_TIME_CHANGED,
            Intent.ACTION_TIMEZONE_CHANGED,
            -> AlarmStore.get(context).rescheduleAll()
        }
    }
}

/** アプリの画面が前面に出ているか（出ていれば返信は通知しない）。 */
object AppVisibility {
    @Volatile
    private var started = 0

    val inForeground: Boolean get() = started > 0

    @Synchronized
    fun onStart() {
        started++
    }

    @Synchronized
    fun onStop() {
        started = (started - 1).coerceAtLeast(0)
    }
}
