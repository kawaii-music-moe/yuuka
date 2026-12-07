package moe.kawaiimusic.agentdesk.ui.screens

import android.Manifest
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import moe.kawaiimusic.agentdesk.device.AppNotifications
import moe.kawaiimusic.agentdesk.device.PushRegistration
import moe.kawaiimusic.agentdesk.device.DeviceSettings
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

/**
 * 設定画面の「この端末」: サーバーからの通知（FCM）・通知の種類・位置情報の共有。
 *
 * 値は端末内（[DeviceSettings]）に保存し、サーバーへは FCM の登録の `caps` で「位置情報を渡せるか」だけを伝える。
 */
@Composable
fun DeviceSection() {
    val context = LocalContext.current
    val settings = remember { DeviceSettings(context) }
    val pushStatus by PushRegistration.status.collectAsState()
    // 端末の設定画面から戻ったとき・許可ダイアログのあとに読み直す。
    var version by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        version++
        onPauseOrDispose { }
    }
    fun changed() {
        version++
        PushRegistration.refresh(context)
    }

    val askNotifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (!granted) openAppSettings(context)
        changed()
    }
    val askBackgroundLocation = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { changed() }
    val askLocation = rememberLauncherForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { result ->
        if (result.values.any { it }) {
            // 位置情報の「常に許可」は、通常の許可のあとで別に求める決まり（Android 11 以降は設定画面へ移る）。
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q && !settings.locationPermitted()) {
                askBackgroundLocation.launch(Manifest.permission.ACCESS_BACKGROUND_LOCATION)
            }
        } else {
            settings.locationSharing = false
        }
        changed()
    }

    // version が変わるたびに作り直し、下の値（許可・設定）を端末から読み直す。
    key(version) { Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Toggle(
            "サーバーからの通知を受け取る",
            "アプリを閉じていても、Google Play 開発者サービス（FCM）経由で通知を受け取り、エージェントが位置情報の取得やアラームの登録をできるようにします。",
            settings.linkEnabled,
        ) { on ->
            settings.linkEnabled = on
            changed()
        }
        if (settings.linkEnabled) {
            when (pushStatus) {
                PushRegistration.Status.ServerDisabled -> Notice("このサーバーは FCM での通知に対応していません（サーバーの FCM_* の設定が必要です）。")
                PushRegistration.Status.Unavailable -> Notice("この端末では Google Play 開発者サービスが使えないため、通知を受け取れません。")
                PushRegistration.Status.Failed -> Warning("通知の登録に失敗しました。", "再試行") { PushRegistration.refresh(context) }
                else -> Unit
            }
        }

        if (!AppNotifications.canPost(context)) {
            Warning("通知が許可されていません。", "許可する") {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    askNotifications.launch(Manifest.permission.POST_NOTIFICATIONS)
                } else {
                    openAppSettings(context)
                }
            }
        }
        Toggle("返信を通知", "アプリを開いていないときに、エージェントの返信が届いたら通知します。", settings.notifyReplies, enabled = settings.linkEnabled) {
            settings.notifyReplies = it
            version++
        }
        Toggle("お知らせを通知", "リマインド・予定・定期タスクの結果などを通知します。", settings.notifyNotices, enabled = settings.linkEnabled) {
            settings.notifyNotices = it
            version++
        }

        Toggle(
            "位置情報の共有",
            "オンにすると、エージェントが必要なときにこの端末の現在地（GPS）を取得できます。位置はその場で返すだけで、サーバーには保存しません。",
            settings.locationSharing,
            enabled = settings.linkEnabled,
        ) { on ->
            settings.locationSharing = on
            if (on && !settings.locationPermitted()) {
                askLocation.launch(arrayOf(Manifest.permission.ACCESS_FINE_LOCATION, Manifest.permission.ACCESS_COARSE_LOCATION))
            }
            changed()
        }
        if (settings.locationSharing && !settings.locationPermitted()) {
            Warning("位置情報を「常に許可」にしてください（アプリを閉じているときも取得するため）。", "設定を開く") {
                openAppSettings(context)
            }
        }

    } }
}

@Composable
private fun Toggle(title: String, description: String, checked: Boolean, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, fontSize = 14.sp, color = if (enabled) AgentColors.TextHigh else AgentColors.TextMedium)
            Text(description, fontSize = 12.sp, color = AgentColors.TextMedium, modifier = Modifier.padding(top = 2.dp))
        }
        Switch(checked = checked && enabled, onCheckedChange = onChange, enabled = enabled)
    }
}

@Composable
private fun Notice(text: String) {
    Text(text, fontSize = 12.sp, color = AgentColors.TextMedium)
}

@Composable
private fun Warning(text: String, action: String, onClick: () -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Text(text, fontSize = 12.sp, color = AgentColors.Error, modifier = Modifier.weight(1f).padding(end = 12.dp))
        OutlinedButton(onClick = onClick) { Text(action) }
    }
}

private fun openAppSettings(context: Context) {
    runCatching {
        context.startActivity(
            Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }
}

