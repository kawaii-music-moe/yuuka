package moe.kawaiimusic.agentdesk.watch

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import moe.kawaiimusic.agentdesk.wear.WatchAlarm
import moe.kawaiimusic.agentdesk.wear.WatchChatReply

/** 時計のアプリが出す通知。 */
object WatchNotifications {
    /** 画面が見えていないときに届いた返事・送れなかった知らせ。 */
    private const val CHANNEL_CHAT = "chat"

    /** スマホで鳴っているアラーム（振動は [AlarmVibrator] が行うので、チャンネル自体は控えめな振動）。 */
    private const val CHANNEL_ALARM = "alarm"

    private const val ID_ALARM = 1
    private const val ID_REPLY = 2
    private const val ID_ERROR = 3

    /**
     * 通知を出す PendingIntent の共通のフラグ。extras だけが違うものは同じ PendingIntent とみなされるので、
     * 前のアラームの情報が残らないよう、いつも新しい中身に入れ替える。
     */
    const val PENDING_FLAGS = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE

    fun ensureChannels(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.createNotificationChannels(
            listOf(
                NotificationChannel(CHANNEL_CHAT, "返事", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "時計から話しかけた指示への返事"
                },
                NotificationChannel(CHANNEL_ALARM, "アラーム", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "スマホで鳴っているアラーム"
                    setSound(null, null)
                    lockscreenVisibility = Notification.VISIBILITY_PUBLIC
                },
            ),
        )
    }

    /** 通知の実行時の許可（Wear OS 4 以降）をもらっているか。 */
    fun hasPermission(context: Context): Boolean =
        ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    /** 返事を待っていた画面が閉じられたあとや、読み上げがオフで画面が消えているときに届いた返事。 */
    fun reply(context: Context, reply: WatchChatReply) {
        post(context, ID_REPLY, chatNotification(context, reply.agentName, reply.text))
    }

    /** 送れなかった・届かなかった知らせ（画面で伝えられないとき）。 */
    fun error(context: Context, message: String) {
        post(context, ID_ERROR, chatNotification(context, "Yuuka", message))
    }

    /** 鳴っているアラーム。全画面で [AlarmActivity] を開き、通知のボタンからも止められるようにする。 */
    fun alarm(context: Context, alarm: WatchAlarm) {
        post(context, ID_ALARM, alarmNotification(context, alarm))
    }

    fun cancelAlarm(context: Context) {
        NotificationManagerCompat.from(context).cancel(ID_ALARM)
    }

    private fun chatNotification(context: Context, title: String, body: String): Notification =
        NotificationCompat.Builder(context, CHANNEL_CHAT)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setCategory(NotificationCompat.CATEGORY_MESSAGE)
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setAutoCancel(true)
            .setContentIntent(
                PendingIntent.getActivity(
                    context,
                    0,
                    Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP),
                    PENDING_FLAGS,
                ),
            )
            .build()

    private fun alarmNotification(context: Context, alarm: WatchAlarm): Notification =
        NotificationCompat.Builder(context, CHANNEL_ALARM)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(alarm.displayLabel)
            .setContentText(alarm.time)
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setOngoing(true)
            // アプリが終了していて片付けられないときも、利用者が消せない通知を残さない。
            .setTimeoutAfter(ALARM_LIMIT_MS)
            .setFullScreenIntent(
                PendingIntent.getActivity(context, 0, AlarmActivity.intent(context, alarm), PENDING_FLAGS),
                true,
            )
            .addAction(0, "停止", AlarmActionReceiver.pending(context, AlarmAction.Dismiss, alarm))
            .addAction(0, "スヌーズ", AlarmActionReceiver.pending(context, AlarmAction.Snooze, alarm))
            .build()

    private fun canPost(context: Context): Boolean =
        hasPermission(context) && NotificationManagerCompat.from(context).areNotificationsEnabled()

    private fun post(context: Context, id: Int, notification: Notification) {
        if (!canPost(context)) return
        ensureChannels(context)
        try {
            NotificationManagerCompat.from(context).notify(id, notification)
        } catch (_: SecurityException) {
        }
    }
}
