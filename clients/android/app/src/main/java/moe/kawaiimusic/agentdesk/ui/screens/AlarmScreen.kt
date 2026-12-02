package moe.kawaiimusic.agentdesk.ui.screens

import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.compose.foundation.clickable
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import moe.kawaiimusic.agentdesk.alarm.Alarm
import moe.kawaiimusic.agentdesk.alarm.AlarmStore
import moe.kawaiimusic.agentdesk.alarm.DAY_LABELS
import moe.kawaiimusic.agentdesk.alarm.formatTrigger
import moe.kawaiimusic.agentdesk.alarm.repeatText
import moe.kawaiimusic.agentdesk.device.AppNotifications
import moe.kawaiimusic.agentdesk.ui.components.AccentBox
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.PageTitle
import moe.kawaiimusic.agentdesk.ui.components.StateText
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

/** 端末のアラーム（一覧・追加・編集・オン／オフ）。エージェントが登録したものもここに出る。 */
@Composable
fun AlarmScreen() {
    val context = LocalContext.current
    val store = remember { AlarmStore.get(context) }
    val alarms by store.alarms.collectAsState()
    var editing by remember { mutableStateOf<Alarm?>(null) }
    // 端末の設定画面から戻ってきたら、許可の状態を読み直す。
    var resumed by remember { mutableIntStateOf(0) }
    LifecycleResumeEffect(Unit) {
        resumed++
        onPauseOrDispose { }
    }

    ScreenColumn {
        PageTitle("アラーム", "この端末で鳴るアラームです。エージェントに「7 時に起こして」と頼んでも登録できます") {
            Button(onClick = { editing = Alarm(id = 0, hour = 7, minute = 0) }) { Text("追加") }
        }
        key(resumed) { PermissionNotes(context, store) }
        if (alarms.isEmpty()) StateText("アラームはまだありません。")
        alarms.forEach { alarm ->
            Divider()
            AlarmRow(
                alarm = alarm,
                next = store.nextTrigger(alarm),
                onToggle = { on -> store.update(alarm.copy(enabled = on, snoozedUntil = null)) },
                onClick = { editing = alarm },
            )
        }
    }

    editing?.let { target ->
        AlarmEditor(
            initial = target,
            onDismiss = { editing = null },
            onSave = { edited ->
                if (edited.id == 0L) store.add(edited) else store.update(edited)
                editing = null
            },
            onDelete = if (target.id == 0L) null else ({
                store.delete(target.id)
                editing = null
            }),
        )
    }
}

/** アラームが確実に鳴るための許可が欠けていれば、理由と設定画面へのボタンを出す。 */
@Composable
private fun PermissionNotes(context: Context, store: AlarmStore) {
    Column(Modifier.padding(bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (!AppNotifications.canPost(context)) {
            Note("通知が許可されていないため、アラームの画面や停止ボタンが出ないことがあります。") {
                openSettings(context, Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName))
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && !store.canScheduleExact()) {
            Note("「アラームとリマインダー」が許可されていないため、時刻どおりに鳴らないことがあります。") {
                openSettings(context, Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.parse("package:${context.packageName}")))
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
            context.getSystemService(NotificationManager::class.java)?.canUseFullScreenIntent() == false
        ) {
            Note("「全画面通知」が許可されていないため、ロック中に停止画面が開かないことがあります。") {
                openSettings(context, Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT, Uri.parse("package:${context.packageName}")))
            }
        }
    }
}

@Composable
private fun Note(text: String, onOpen: () -> Unit) {
    AccentBox(accent = AgentColors.Error) {
        Text(text, fontSize = 13.sp, modifier = Modifier.weight(1f))
        TextButton(onClick = onOpen) { Text("設定") }
    }
}

private fun openSettings(context: Context, intent: Intent) {
    runCatching { context.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
        .onFailure {
            runCatching {
                context.startActivity(
                    Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}"))
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
                )
            }
        }
}

@Composable
private fun AlarmRow(alarm: Alarm, next: Long?, onToggle: (Boolean) -> Unit, onClick: () -> Unit) {
    val dim = if (alarm.enabled) AgentColors.TextHigh else AgentColors.TextMedium
    Row(
        Modifier.fillMaxWidth().clickable(onClick = onClick).padding(vertical = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(alarm.timeText, fontSize = 34.sp, fontWeight = FontWeight.Light, color = dim)
            val detail = listOf(alarm.label, alarm.repeatText()).filter { it.isNotBlank() }.joinToString(" ・ ")
            Text(detail, fontSize = 13.sp, color = AgentColors.TextMedium)
            if (alarm.enabled && next != null) {
                val prefix = if (alarm.snoozedUntil != null && alarm.snoozedUntil == next) "スヌーズ中: " else "次回: "
                Text(prefix + formatTrigger(next), fontSize = 12.sp, color = MaterialTheme.colorScheme.primary)
            }
        }
        Switch(checked = alarm.enabled, onCheckedChange = onToggle)
    }
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun AlarmEditor(initial: Alarm, onDismiss: () -> Unit, onSave: (Alarm) -> Unit, onDelete: (() -> Unit)?) {
    val time = rememberTimePickerState(initialHour = initial.hour, initialMinute = initial.minute, is24Hour = true)
    var days by remember { mutableStateOf(initial.days.toSet()) }
    var label by remember { mutableStateOf(initial.label) }
    var vibrate by remember { mutableStateOf(initial.vibrate) }
    var snooze by remember { mutableIntStateOf(initial.snoozeMinutes) }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(if (initial.id == 0L) "アラームを追加" else "アラームを編集") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                TimePicker(state = time)
                Text("繰り返し（選ばなければ 1 回だけ）", fontSize = 13.sp, color = AgentColors.TextMedium)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    DAY_LABELS.forEachIndexed { index, name ->
                        val day = index + 1
                        FilterChip(
                            selected = day in days,
                            onClick = { days = if (day in days) days - day else days + day },
                            label = { Text(name) },
                        )
                    }
                }
                OutlinedTextField(label, { label = it.take(60) }, label = { Text("名前（任意）") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("バイブレーション", modifier = Modifier.weight(1f))
                    Switch(checked = vibrate, onCheckedChange = { vibrate = it })
                }
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("スヌーズ", modifier = Modifier.weight(1f))
                    listOf(5, 10, 15).forEach { minutes ->
                        FilterChip(selected = snooze == minutes, onClick = { snooze = minutes }, label = { Text("$minutes 分") })
                    }
                }
                if (onDelete != null) {
                    OutlinedButton(onClick = onDelete, modifier = Modifier.fillMaxWidth()) { Text("削除", color = AgentColors.Error) }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                onSave(
                    initial.copy(
                        hour = time.hour,
                        minute = time.minute,
                        days = days.sorted(),
                        // 曜日を選んだら日付指定は外す。時刻を変えたら日付指定も外す（エージェントが登録した日付のまま別の時刻にならないように）。
                        date = initial.date.takeIf { days.isEmpty() && time.hour == initial.hour && time.minute == initial.minute },
                        label = label.trim(),
                        vibrate = vibrate,
                        snoozeMinutes = snooze,
                        enabled = true,
                        snoozedUntil = null,
                    ),
                )
            }) { Text("保存") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("キャンセル") } },
    )
}
