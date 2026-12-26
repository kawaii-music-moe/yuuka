package moe.kawaiimusic.agentdesk.device

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import moe.kawaiimusic.agentdesk.MainActivity
import moe.kawaiimusic.agentdesk.R

/**
 * アプリが出す通知（チャンネルの作成と、返信・お知らせの通知）。
 *
 * チャンネルは種類ごとに分け、利用者が端末の設定で個別に音やオン・オフを変えられるようにする。
 */
object AppNotifications {
    /** 以前の常駐接続中の表示（FCM に移ったので使わない。更新した端末から消す）。 */
    private const val CHANNEL_LINK_OLD = "link"

    /** エージェントからのチャットの返信。 */
    const val CHANNEL_REPLY = "reply"

    /** リマインド・予定・定期タスクなどのお知らせ。 */
    const val CHANNEL_NOTICE = "notice"

    /** アラームの鳴動（音はサービスが鳴らすので、チャンネル自体は無音）。 */
    const val CHANNEL_ALARM = "alarm"

    /** 時計からの指示を送っている間の表示（Android 11 以前だけ。重要度は最小）。 */
    const val CHANNEL_WATCH = "watch"

    const val ID_ALARM = 2
    const val ID_WATCH_RELAY = 3
    private const val ID_DYNAMIC_BASE = 1000
    private const val ID_REPLY_BASE = 100_000

    fun ensureChannels(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java) ?: return
        manager.deleteNotificationChannel(CHANNEL_LINK_OLD)
        manager.createNotificationChannels(
            listOf(
                NotificationChannel(CHANNEL_REPLY, "チャットの返信", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "アプリを開いていないときに届いたエージェントの返信"
                },
                NotificationChannel(CHANNEL_NOTICE, "お知らせ", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "リマインド・予定・定期タスクの結果など"
                },
                NotificationChannel(CHANNEL_ALARM, "アラーム", NotificationManager.IMPORTANCE_HIGH).apply {
                    description = "鳴っているアラーム"
                    setSound(null, null)
                    enableVibration(false)
                    lockscreenVisibility = android.app.Notification.VISIBILITY_PUBLIC
                },
                NotificationChannel(CHANNEL_WATCH, "時計との連携", NotificationManager.IMPORTANCE_MIN).apply {
                    description = "時計から話しかけた指示を送っている間の表示"
                },
            ),
        )
    }

    /** 通知を出せるか（Android 13 以降は実行時の許可が要る）。 */
    fun canPost(context: Context): Boolean =
        (
            Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
                ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED
            ) && NotificationManagerCompat.from(context).areNotificationsEnabled()

    /** チャットの返信。タップでそのエージェントのチャットを開く。 */
    fun reply(context: Context, agentId: String, agentName: String, preview: String) {
        // エージェントごとに 1 件（同じエージェントの次の返信で置き換える）。
        post(context, CHANNEL_REPLY, ID_REPLY_BASE + (agentId.hashCode() and 0xffff), agentName, preview, openChat(context, agentId))
    }

    /** お知らせ。タップでそのエージェントのチャットを開く。 */
    fun notice(context: Context, agentId: String, title: String, body: String) {
        post(context, CHANNEL_NOTICE, nextId(), title, body, openChat(context, agentId))
    }

    private fun post(context: Context, channel: String, id: Int, title: String, body: String, tap: PendingIntent) {
        if (!canPost(context)) return
        ensureChannels(context)
        val notification = NotificationCompat.Builder(context, channel)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setPriority(NotificationCompat.PRIORITY_HIGH)
            .setCategory(if (channel == CHANNEL_REPLY) NotificationCompat.CATEGORY_MESSAGE else NotificationCompat.CATEGORY_REMINDER)
            .setContentIntent(tap)
            .setAutoCancel(true)
            .build()
        try {
            NotificationManagerCompat.from(context).notify(id, notification)
        } catch (_: SecurityException) {
            // 通知の許可が取り消された直後など。
        }
    }

    private fun openChat(context: Context, agentId: String): PendingIntent = PendingIntent.getActivity(
        context,
        agentId.hashCode(),
        Intent(context, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .putExtra(MainActivity.EXTRA_OPEN, MainActivity.OPEN_CHAT)
            .putExtra(MainActivity.EXTRA_AGENT_ID, agentId),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    private var counter = 0

    @Synchronized
    private fun nextId(): Int {
        counter = (counter + 1) % 10_000
        return ID_DYNAMIC_BASE + counter
    }
}
