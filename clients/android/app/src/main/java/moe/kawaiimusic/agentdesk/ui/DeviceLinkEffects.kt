package moe.kawaiimusic.agentdesk.ui

import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.platform.LocalContext
import moe.kawaiimusic.agentdesk.AppContainer
import moe.kawaiimusic.agentdesk.MainActivity
import moe.kawaiimusic.agentdesk.data.AgentStore
import moe.kawaiimusic.agentdesk.device.AppNotifications
import moe.kawaiimusic.agentdesk.device.PushRegistration
import moe.kawaiimusic.agentdesk.device.DeviceSettings

/**
 * ログイン後の端末連携:
 * - FCM に登録し、届いているイベント（通知・位置情報・エージェントからのアラーム）を読む。
 * - 通知の許可（Android 13 以降）を、最初の 1 回だけ尋ねる（断られたら設定画面から変えてもらう）。
 * - 通知から開かれたら、その画面（とエージェント）へ移る。
 *
 * NavHost と同じコンポーザブルの中で呼ぶ（画面の移動は NavHost のグラフができてから行う）。
 */
@Composable
fun DeviceLinkEffects(container: AppContainer, agents: AgentStore, onLoadAgents: () -> Unit, go: (Screen) -> Unit) {
    val context = LocalContext.current
    val askNotifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { }
    LaunchedEffect(Unit) {
        PushRegistration.refresh(context)
        val settings = DeviceSettings(context)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !AppNotifications.canPost(context) && !settings.askedNotificationPermission) {
            settings.askedNotificationPermission = true
            askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
    val request = container.openRequest
    LaunchedEffect(request) {
        request ?: return@LaunchedEffect
        container.openRequest = null
        request.agentId?.takeIf { it.isNotEmpty() && it != agents.selectedId }?.let(agents::select)
        // 通知の後に消えた・共有が外れたエージェントかもしれない。取り直すと、一覧に無ければ先頭が選ばれる。
        if (agents.selected == null) onLoadAgents()
        go(
            when (request.target) {
                MainActivity.OPEN_ALARMS -> Screen.Alarm
                else -> Screen.Chat
            },
        )
    }
}
