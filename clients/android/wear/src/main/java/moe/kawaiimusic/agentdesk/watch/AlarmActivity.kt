package moe.kawaiimusic.agentdesk.watch

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.wear.compose.material.MaterialTheme

/**
 * スマホで鳴っているアラームの画面（画面が消えていても出る）。停止・スヌーズはスマホのアラームにも効く。
 * スワイプでは閉じない（閉じてもスマホは鳴り続けるため）。
 */
class AlarmActivity : ComponentActivity() {
    private val handler = Handler(Looper.getMainLooper())
    private val autoClose = Runnable { finish() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setShowWhenLocked(true)
        setTurnScreenOn(true)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        // 作り直し（回転など）では戻さない（止めたあとに古い Intent から鳴っている扱いに戻さないため）。
        if (savedInstanceState == null) restoreFrom(intent)
        // スマホが自動で止める（10 分）ころには閉じる。止まった知らせが届かなかったときの保険。
        handler.postDelayed(autoClose, AUTO_CLOSE_MS)
        setContent {
            MaterialTheme {
                val alarm by WatchAlarms.ringing.collectAsState()
                LaunchedEffect(alarm) {
                    if (alarm == null) finish()
                }
                alarm?.let { AlarmScreen(it, onAction = ::resolve) }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        restoreFrom(intent)
    }

    override fun onStart() {
        super.onStart()
        // 画面が出ている間は止めるまで振動し続ける。
        if (WatchAlarms.ringing.value?.vibrate == true) AlarmVibrator.vibrateUntilCancelled(this)
    }

    override fun onStop() {
        super.onStop()
        // 画面を離れたら（別のアプリ・時計の画面が消えた）振動は止める。通知のボタンからも止められる。
        if (!isChangingConfigurations) AlarmVibrator.cancel(this)
    }

    override fun onDestroy() {
        handler.removeCallbacks(autoClose)
        super.onDestroy()
    }

    private fun resolve(action: AlarmAction) {
        WatchAlarms.resolve(this, action)
        finish()
    }

    private fun restoreFrom(intent: Intent?) {
        val json = intent?.getStringExtra(EXTRA_ALARM) ?: return
        decodeText(WatchAlarm.serializer(), json)?.let(WatchAlarms::restore)
    }

    companion object {
        private const val EXTRA_ALARM = "alarm"
        private const val AUTO_CLOSE_MS = 10 * 60_000L

        fun intent(context: Context, alarm: WatchAlarm? = null): Intent = Intent(context, AlarmActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_USER_ACTION or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .apply { if (alarm != null) putExtra(EXTRA_ALARM, encodeText(WatchAlarm.serializer(), alarm)) }
    }
}
