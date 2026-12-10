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

/** 時計のアプリが出す通知。 */
object WatchNotifications {
    /** 会話モードで、画面を閉じたあとに届いた返事・送れなかった知らせ。 */
    const val CHANNEL_CHAT = "chat"

    /** スマホで鳴っているアラーム（振動は [WatchAlarms] が行うので、チャンネル自体は控えめな振動）。 */
    const val CHANNEL_ALARM = "alarm"

    const val ID_ALARM = 1
    private const val ID_REPLY = 2
    private const val ID_ERROR = 3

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

    /** 通知を出す PendingIntent の共通のフラグ。 */
    const val PENDING_FLAGS = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE

    /** 通知の実行時の許可（Wear OS 4 以降）をもらっているか。 */
    fun hasPermission(context: Context): Boolean =
        ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    private fun canPost(context: Context): Boolean =
        hasPermission(context) && NotificationManagerCompat.from(context).areNotificationsEnabled()

    fun reply(context: Context, reply: WatchChatReply) {
        post(context, ID_REPLY, chat(context, reply.agentName, reply.text))
    }

    fun chatError(context: Context, message: String) {
        post(context, ID_ERROR, chat(context, "Yuuka", message))
    }

    private fun chat(context: Context, title: String, body: String): Notification =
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

    fun post(context: Context, id: Int, notification: Notification) {
        if (!canPost(context)) return
        ensureChannels(context)
        try {
            NotificationManagerCompat.from(context).notify(id, notification)
        } catch (_: SecurityException) {
        }
    }

    fun cancel(context: Context, id: Int) {
        NotificationManagerCompat.from(context).cancel(id)
    }
}
