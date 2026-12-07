package moe.kawaiimusic.agentdesk.alarm

import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import moe.kawaiimusic.agentdesk.R
import moe.kawaiimusic.agentdesk.device.AppNotifications
import moe.kawaiimusic.agentdesk.wear.WatchLink

/**
 * 鳴っているアラーム（音・バイブ・全画面の通知）。停止かスヌーズ、または [AUTO_STOP_MS] で止まる。
 *
 * 鳴り始めた時点で、1 回だけのアラームはオフにし、繰り返しは次回を登録する（鳴っている間に端末が
 * 再起動しても同じアラームを二度鳴らさない）。
 */
class AlarmRingService : Service() {
    private var player: MediaPlayer? = null
    private var vibrator: Vibrator? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private val handler = Handler(Looper.getMainLooper())
    private val autoStop = Runnable { dismiss() }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val id = intent?.getLongExtra(EXTRA_ID, -1L) ?: -1L
        when (intent?.action) {
            ACTION_DISMISS -> dismiss()
            ACTION_SNOOZE -> snooze(id)
            else -> ring(id)
        }
        return START_NOT_STICKY
    }

    private fun ring(id: Long) {
        val store = AlarmStore.get(this)
        val alarm = store.get(id)
        if (alarm == null) {
            if (_ringing.value == null) stopSelf()
            return
        }
        AppNotifications.ensureChannels(this)
        ServiceCompat.startForeground(
            this,
            AppNotifications.ID_ALARM,
            notification(alarm),
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK else 0,
        )
        store.update(alarm.afterRinging())
        stopSound()
        _ringing.value = alarm
        startSound(alarm)
        // 時計（clients/android/wear）も振動させ、時計から停止・スヌーズできるようにする。
        WatchLink.alarmRinging(this, alarm)
        handler.removeCallbacks(autoStop)
        handler.postDelayed(autoStop, AUTO_STOP_MS)
        // 画面が消えていても、全画面の通知（AlarmActivity）が出る。出せない端末向けに直接も開く。
        runCatching { startActivity(AlarmActivity.intent(this)) }
    }

    private fun snooze(id: Long) {
        val store = AlarmStore.get(this)
        val alarm = store.get(id) ?: _ringing.value
        if (alarm != null) {
            val until = System.currentTimeMillis() + alarm.snoozeMinutes.coerceIn(1, 60) * 60_000L
            // 1 回だけのアラームは鳴った時点でオフにしているので、スヌーズの間だけ戻す。
            store.update((store.get(alarm.id) ?: alarm).copy(enabled = true, snoozedUntil = until))
        }
        dismiss()
    }

    private fun dismiss() {
        handler.removeCallbacks(autoStop)
        stopSound()
        _ringing.value?.let { WatchLink.alarmStopped(this, it.id) }
        _ringing.value = null
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun startSound(alarm: Alarm) {
        wakeLock = getSystemService(PowerManager::class.java)
            ?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "yuuka:alarm")
            ?.apply { acquire(AUTO_STOP_MS + 10_000) }
        val uri = RingtoneManager.getActualDefaultRingtoneUri(this, RingtoneManager.TYPE_ALARM)
            ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM)
            ?: RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE)
        player = runCatching {
            MediaPlayer().apply {
                setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_ALARM)
                        .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                        .build(),
                )
                setDataSource(this@AlarmRingService, uri)
                isLooping = true
                prepare()
                start()
            }
        }.getOrNull()
        if (alarm.vibrate) {
            vibrator = vibrator().also {
                it?.vibrate(VibrationEffect.createWaveform(longArrayOf(0, 800, 600), 0))
            }
        }
    }

    private fun stopSound() {
        runCatching { player?.stop() }
        player?.release()
        player = null
        vibrator?.cancel()
        vibrator = null
        wakeLock?.takeIf { it.isHeld }?.release()
        wakeLock = null
    }

    private fun vibrator(): Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        getSystemService(VibratorManager::class.java)?.defaultVibrator
    } else {
        @Suppress("DEPRECATION")
        getSystemService(Vibrator::class.java)
    }

    private fun notification(alarm: Alarm) = NotificationCompat.Builder(this, AppNotifications.CHANNEL_ALARM)
        .setSmallIcon(R.drawable.ic_launcher_monochrome)
        .setContentTitle(alarm.label.ifBlank { "アラーム" })
        .setContentText(alarm.timeText)
        .setCategory(NotificationCompat.CATEGORY_ALARM)
        .setPriority(NotificationCompat.PRIORITY_MAX)
        .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
        .setOngoing(true)
        .setFullScreenIntent(
            PendingIntent.getActivity(this, 0, AlarmActivity.intent(this), PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE),
            true,
        )
        .addAction(0, "スヌーズ", servicePending(ACTION_SNOOZE, alarm.id, 1))
        .addAction(0, "停止", servicePending(ACTION_DISMISS, alarm.id, 2))
        .build()

    private fun servicePending(action: String, id: Long, requestCode: Int): PendingIntent = PendingIntent.getService(
        this,
        requestCode,
        Intent(this, AlarmRingService::class.java).setAction(action).putExtra(EXTRA_ID, id),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
    )

    override fun onDestroy() {
        handler.removeCallbacks(autoStop)
        stopSound()
        _ringing.value?.let { WatchLink.alarmStopped(this, it.id) }
        _ringing.value = null
        super.onDestroy()
    }

    companion object {
        private const val ACTION_RING = "moe.kawaiimusic.agentdesk.alarm.RING_START"
        private const val ACTION_SNOOZE = "moe.kawaiimusic.agentdesk.alarm.SNOOZE"
        private const val ACTION_DISMISS = "moe.kawaiimusic.agentdesk.alarm.DISMISS"
        private const val EXTRA_ID = "alarmId"

        /** 鳴り続ける最長時間（止められなければ 10 分で止める）。 */
        private const val AUTO_STOP_MS = 10 * 60_000L

        private val _ringing = MutableStateFlow<Alarm?>(null)

        /** 鳴っているアラーム（AlarmActivity が表示に使い、null になったら閉じる）。 */
        val ringing: StateFlow<Alarm?> = _ringing.asStateFlow()

        fun ringIntent(context: Context, id: Long): Intent =
            Intent(context, AlarmRingService::class.java).setAction(ACTION_RING).putExtra(EXTRA_ID, id)

        fun snooze(context: Context, id: Long) {
            context.startService(Intent(context, AlarmRingService::class.java).setAction(ACTION_SNOOZE).putExtra(EXTRA_ID, id))
        }

        fun dismiss(context: Context) {
            context.startService(Intent(context, AlarmRingService::class.java).setAction(ACTION_DISMISS))
        }
    }
}
