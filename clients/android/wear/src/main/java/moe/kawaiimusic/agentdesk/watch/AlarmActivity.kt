package moe.kawaiimusic.agentdesk.watch

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.lifecycle.lifecycleScope
import androidx.wear.compose.material.MaterialTheme
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.wear.WatchAlarm

/**
 * スマホで鳴っているアラームの画面（画面が消えていても出る）。停止・スヌーズはスマホのアラームにも効く。
 * スワイプでは閉じない（閉じてもスマホは鳴り続けるため）。
 */
class AlarmActivity : ComponentActivity() {
    private val handler = Handler(Looper.getMainLooper())
    private val dim = Runnable { setBrightness(DIM_BRIGHTNESS) }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setShowWhenLocked(true)
        setTurnScreenOn(true)
        // 画面が消えると onStop で振動も止まるので、鳴っている間は点けたままにする。電池のために、しばらくしたら暗くする。
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        brighten()
        // 作り直し（回転など）では戻さない（止めたあとに古い Intent から鳴っている扱いに戻さないため）。
        if (savedInstanceState == null) restoreFrom(intent)
        // 鳴り終えたら（止めた・スマホで止まった・時間切れ）閉じる。画面が隠れている間も閉じられるよう、Compose の外で待つ。
        lifecycleScope.launch {
            WatchAlarms.ringing.first { it == null }
            finish()
        }
        setContent {
            MaterialTheme {
                val alarm by WatchAlarms.ringing.collectAsState()
                alarm?.let { current -> AlarmScreen(current, onAction = { WatchAlarms.resolve(this, it, current) }) }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        restoreFrom(intent)
        brighten()
    }

    /** 触ったら明るさを戻す。 */
    override fun onUserInteraction() {
        super.onUserInteraction()
        brighten()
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
        handler.removeCallbacks(dim)
        super.onDestroy()
    }

    /** 端末の設定の明るさに戻し、[DIM_AFTER_MS] 後に暗くする。 */
    private fun brighten() {
        handler.removeCallbacks(dim)
        setBrightness(WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE)
        handler.postDelayed(dim, DIM_AFTER_MS)
    }

    private fun setBrightness(value: Float) {
        val attributes = window.attributes
        if (attributes.screenBrightness == value) return
        attributes.screenBrightness = value
        window.attributes = attributes
    }

    private fun restoreFrom(intent: Intent?) {
        intent?.alarm()?.let { WatchAlarms.restore(this, it) }
    }

    companion object {
        /** 画面を暗くするまでの時間と、暗くしたときの明るさ（0〜1。文字とボタンは読める程度に残す）。 */
        private const val DIM_AFTER_MS = 60_000L
        private const val DIM_BRIGHTNESS = 0.05f

        fun intent(context: Context, alarm: WatchAlarm? = null): Intent = Intent(context, AlarmActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_USER_ACTION or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .apply { if (alarm != null) putAlarm(alarm) }
    }
}
