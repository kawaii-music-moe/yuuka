package moe.kawaiimusic.agentdesk.watch

import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AlarmOff
import androidx.compose.material.icons.filled.Snooze
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.wear.compose.material.Button
import androidx.wear.compose.material.ButtonDefaults
import androidx.wear.compose.material.Icon
import androidx.wear.compose.material.MaterialTheme
import androidx.wear.compose.material.Text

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
                val current = alarm ?: return@MaterialTheme
                Column(
                    Modifier.fillMaxSize().padding(horizontal = 20.dp, vertical = 24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterVertically),
                ) {
                    Text(current.time, fontSize = 40.sp, fontWeight = FontWeight.Light)
                    Text(
                        current.label.ifBlank { "アラーム" },
                        style = MaterialTheme.typography.body2,
                        color = MaterialTheme.colors.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Row(Modifier.padding(top = 8.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        Button(
                            onClick = { stop(snooze = true) },
                            colors = ButtonDefaults.secondaryButtonColors(),
                            modifier = Modifier.size(ButtonDefaults.DefaultButtonSize),
                        ) { Icon(Icons.Filled.Snooze, contentDescription = "スヌーズ（${current.snoozeMinutes} 分）") }
                        Button(
                            onClick = { stop(snooze = false) },
                            modifier = Modifier.size(ButtonDefaults.LargeButtonSize),
                        ) { Icon(Icons.Filled.AlarmOff, contentDescription = "停止") }
                    }
                    Text("${current.snoozeMinutes} 分後にもう一度", style = MaterialTheme.typography.caption3)
                }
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
        if (WatchAlarms.ringing.value?.vibrate == true) WatchAlarms.vibrate(this, repeat = true)
    }

    override fun onStop() {
        super.onStop()
        // 画面を離れたら（別のアプリ・時計の画面が消えた）振動は止める。通知のボタンからも止められる。
        if (!isChangingConfigurations) WatchAlarms.cancelVibration(this)
    }

    override fun onDestroy() {
        handler.removeCallbacks(autoClose)
        super.onDestroy()
    }

    private fun stop(snooze: Boolean) {
        WatchAlarms.stopLocal(this, snooze)
        finish()
    }

    private fun restoreFrom(intent: Intent?) {
        val json = intent?.getStringExtra(EXTRA_ALARM) ?: return
        decode(WatchAlarm.serializer(), json.toByteArray(Charsets.UTF_8))?.let(WatchAlarms::restore)
    }

    companion object {
        private const val EXTRA_ALARM = "alarm"
        private const val AUTO_CLOSE_MS = 10 * 60_000L

        fun intent(context: Context, alarm: WatchAlarm? = null): Intent = Intent(context, AlarmActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_NO_USER_ACTION or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            .apply { if (alarm != null) putExtra(EXTRA_ALARM, String(encode(WatchAlarm.serializer(), alarm), Charsets.UTF_8)) }
    }
}
