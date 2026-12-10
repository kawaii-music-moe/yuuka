package moe.kawaiimusic.agentdesk.watch

import android.app.PendingIntent
import android.content.Context
import android.media.AudioAttributes
import android.os.Build
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.core.app.NotificationCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** 画面と通知に出すアラームの名前（名前が無ければ「アラーム」）。 */
internal val WatchAlarm.displayLabel: String
    get() = label.ifBlank { "アラーム" }

/**
 * スマホで鳴っているアラームを時計でも知らせる（振動・全画面・通知の「停止」「スヌーズ」）。
 *
 * スマホが鳴らし始めると [start]、スマホで止まると [stopped]、時計で止めると [stopLocal]（スマホへも送る）。
 */
object WatchAlarms {
    private val _ringing = MutableStateFlow<WatchAlarm?>(null)

    /** 鳴っているアラーム（[AlarmActivity] が表示に使い、null になったら閉じる）。 */
    val ringing: StateFlow<WatchAlarm?> = _ringing.asStateFlow()

    /** 1 周期（振動 800ms・休み 600ms）。 */
    private val PATTERN = longArrayOf(0, 800, 600)

    /**
     * 画面が出るまでの振動の周期数（約 84 秒）。画面が出ればそちらが止めるまで繰り返す。プロセスが止められても
     * 振動が鳴りっぱなしにならないよう、ここでは有限にする。
     */
    private const val INITIAL_CYCLES = 60

    fun start(context: Context, alarm: WatchAlarm) {
        val app = context.applicationContext
        _ringing.value = alarm
        if (alarm.vibrate) vibrate(app, repeat = false)
        WatchNotifications.post(app, WatchNotifications.ID_ALARM, notification(app, alarm))
        // 全画面の通知で開くが、出せない状態に備えて直接も開いてみる（バックグラウンドからは断られることがある）。
        runCatching { app.startActivity(AlarmActivity.intent(app)) }
    }

    /** スマホでアラームが止まった。 */
    fun stopped(context: Context, id: Long) {
        if (_ringing.value?.id == id) clear(context)
    }

    /** 時計で止めた・スヌーズした。スマホへ伝えてから、時計の振動と画面を閉じる。 */
    fun stopLocal(context: Context, snooze: Boolean, done: () -> Unit = {}) {
        val alarm = _ringing.value
        clear(context)
        if (alarm == null) {
            done()
            return
        }
        val path = if (snooze) WearPaths.ALARM_SNOOZE else WearPaths.ALARM_DISMISS
        PhoneLink.sendDetached(context, path, encode(WatchAlarmRef.serializer(), WatchAlarmRef(alarm.id))) { sent ->
            if (!sent) WatchNotifications.chatError(context.applicationContext, "スマホに届きませんでした。スマホのアラームを止めてください。")
            done()
        }
    }

    /** 画面が出ていない状態（全画面の通知から）で開かれたときに、通知の中身から戻す。 */
    fun restore(alarm: WatchAlarm) {
        if (_ringing.value == null) _ringing.value = alarm
    }

    private fun clear(context: Context) {
        _ringing.value = null
        cancelVibration(context)
        WatchNotifications.cancel(context, WatchNotifications.ID_ALARM)
    }

    /** 振動させる。`repeat` なら止めるまで繰り返す（画面が出ている間だけ使う）。 */
    fun vibrate(context: Context, repeat: Boolean) {
        val vibrator = vibrator(context) ?: return
        val effect = if (repeat) {
            VibrationEffect.createWaveform(PATTERN, 1)
        } else {
            val timings = LongArray(1 + INITIAL_CYCLES * 2) { i -> if (i == 0) 0 else PATTERN[if (i % 2 == 1) 1 else 2] }
            VibrationEffect.createWaveform(timings, -1)
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            vibrator.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_ALARM))
        } else {
            @Suppress("DEPRECATION")
            vibrator.vibrate(effect, AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_ALARM).build())
        }
    }

    fun cancelVibration(context: Context) {
        vibrator(context)?.cancel()
    }

    private fun vibrator(context: Context): Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        context.getSystemService(VibratorManager::class.java)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        context.getSystemService(Vibrator::class.java)
    }

    private fun notification(context: Context, alarm: WatchAlarm) =
        NotificationCompat.Builder(context, WatchNotifications.CHANNEL_ALARM)
            .setSmallIcon(R.drawable.ic_launcher_monochrome)
            .setContentTitle(alarm.displayLabel)
            .setContentText(alarm.time)
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setOngoing(true)
            .setFullScreenIntent(
                PendingIntent.getActivity(
                    context,
                    0,
                    AlarmActivity.intent(context, alarm),
                    WatchNotifications.PENDING_FLAGS,
                ),
                true,
            )
            .addAction(0, "停止", AlarmActionReceiver.pending(context, AlarmActionReceiver.ACTION_DISMISS))
            .addAction(0, "スヌーズ", AlarmActionReceiver.pending(context, AlarmActionReceiver.ACTION_SNOOZE))
            .build()
}
