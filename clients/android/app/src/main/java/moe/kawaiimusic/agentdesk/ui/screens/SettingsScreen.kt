package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.AgentSettings
import moe.kawaiimusic.agentdesk.data.AndroidAppInfo
import moe.kawaiimusic.agentdesk.data.AppUpdater
import moe.kawaiimusic.agentdesk.data.GEMINI_MODELS
import moe.kawaiimusic.agentdesk.ui.components.AccentBox
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.PageTitle
import moe.kawaiimusic.agentdesk.ui.components.SelectField
import moe.kawaiimusic.agentdesk.ui.components.openInBrowser
import moe.kawaiimusic.agentdesk.ui.components.rememberSavedNotice
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

@Composable
fun SettingsScreen(gateway: AgentGateway, onOpenNotes: () -> Unit) {
    var settings by remember { mutableStateOf<AgentSettings?>(null) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf("") }
    var saveError by remember { mutableStateOf("") }
    val saved = rememberSavedNotice()
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    LaunchedEffect(Unit) {
        try {
            settings = gateway.getSettings()
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = "設定を取得できません。"
        } finally {
            loading = false
        }
    }

    fun save() {
        val current = settings ?: return
        saveError = ""
        scope.launch {
            try {
                settings = gateway.saveSettings(current)
                saved.show()
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                saveError = "設定を保存できませんでした。もう一度お試しください。"
            }
        }
    }

    fun authorize() {
        scope.launch {
            try {
                openInBrowser(context, gateway.startGoogleAuthorization())
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                saveError = "Google 連携を開始できませんでした。"
            }
        }
    }

    ScreenColumn {
        PageTitle("設定", "エージェントの連携と応答方針を管理します") {
            Button(onClick = ::save, enabled = settings != null) { Text("保存") }
        }
        PageState(loading, error)
        val current = settings ?: return@ScreenColumn
        if (saved.visible) Text("保存しました。", color = MaterialTheme.colorScheme.primary, fontSize = 13.sp, modifier = Modifier.padding(bottom = 14.dp))
        ErrorText(saveError, Modifier.padding(bottom = 14.dp))

        Section("Google 連携") {
            AccentBox {
                Column(Modifier.weight(1f)) {
                    Text(if (current.googleConnected) "接続済み" else "未接続", fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    Text(
                        current.googleAccount ?: "カレンダーとタスクの連携を有効にします。",
                        fontSize = 12.sp,
                        color = AgentColors.TextMedium,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
                OutlinedButton(onClick = ::authorize) { Text(if (current.googleConnected) "再認証" else "連携する") }
            }
        }
        Section("AI 応答") {
            // 未知のモデル（サーバー側で一覧が増えた等）も選択肢に残して値を失わない。
            val models = if (current.model in GEMINI_MODELS) GEMINI_MODELS else GEMINI_MODELS + current.model
            SelectField("使用モデル", current.model, models, { settings = current.copy(model = it) }, Modifier.fillMaxWidth())
            Text("管理画面の「あなたの設定 › AI モデル」と同じ設定です。秘書の Bot はこのモデルで応答します。", fontSize = 12.sp, color = AgentColors.TextMedium)
        }
        Section("共有ノート") {
            AccentBox {
                Column(Modifier.weight(1f)) {
                    Text("エージェントと共有する長期メモ", fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    Text(
                        "好み・決まりごとなど、エージェントに覚えておいてほしいことを書いておけます。",
                        fontSize = 12.sp,
                        color = AgentColors.TextMedium,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
                OutlinedButton(onClick = onOpenNotes) { Text("開く") }
            }
        }
        // PWA の「Android アプリ」（APK のダウンロード）に当たる欄。アプリ内では更新の確認とインストールにする。
        Section("Android アプリ") { AppUpdateSection() }
        Section("この端末") { DeviceSection() }
    }
}

private sealed interface UpdateState {
    data object Checking : UpdateState
    data object Unavailable : UpdateState
    data class Failed(val message: String) : UpdateState
    data class Ready(val info: AndroidAppInfo) : UpdateState
    data class Downloading(val info: AndroidAppInfo, val progress: Float) : UpdateState
}

@Composable
private fun AppUpdateSection() {
    val context = LocalContext.current
    val updater = remember { AppUpdater(context.applicationContext) }
    val scope = rememberCoroutineScope()
    var state by remember { mutableStateOf<UpdateState>(UpdateState.Checking) }

    fun check() {
        state = UpdateState.Checking
        scope.launch {
            state = try {
                updater.fetchLatest()?.let { UpdateState.Ready(it) } ?: UpdateState.Unavailable
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                UpdateState.Failed("更新を確認できませんでした。")
            }
        }
    }

    fun install(info: AndroidAppInfo) {
        if (!updater.canInstall()) {
            // 初回は「この提供元のアプリを許可」が要る。許可して戻ったらもう一度押してもらう。
            context.startActivity(updater.installPermissionIntent())
            return
        }
        state = UpdateState.Downloading(info, 0f)
        scope.launch {
            try {
                val apk = updater.download { p -> state = UpdateState.Downloading(info, p) }
                state = UpdateState.Ready(info)
                context.startActivity(updater.installIntent(apk))
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                state = UpdateState.Failed("ダウンロードできませんでした。もう一度お試しください。")
            }
        }
    }

    LaunchedEffect(Unit) { check() }

    AccentBox {
        Column(Modifier.weight(1f)) {
            val current = "バージョン ${updater.currentVersionName}（${updater.currentVersionCode}）"
            when (val s = state) {
                UpdateState.Checking -> {
                    Text(current, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    Hint("更新を確認しています…")
                }
                UpdateState.Unavailable -> {
                    Text(current, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    Hint("サーバーに APK が置かれていません。")
                }
                is UpdateState.Failed -> {
                    Text(current, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    ErrorText(s.message, Modifier.padding(top = 4.dp))
                }
                is UpdateState.Ready -> if (updater.isNewer(s.info)) {
                    Text("新しいバージョンがあります", fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    Hint("$current → ${s.info.versionName}（${s.info.versionCode}・${formatBytes(s.info.size)}）")
                } else {
                    Text(current, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    Hint("最新です。")
                }
                is UpdateState.Downloading -> {
                    Text("ダウンロード中…", fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    LinearProgressIndicator(progress = { s.progress }, modifier = Modifier.fillMaxWidth().padding(top = 8.dp))
                }
            }
        }
        when (val s = state) {
            is UpdateState.Ready -> if (updater.isNewer(s.info)) {
                Button(onClick = { install(s.info) }) { Text("更新する") }
            } else {
                OutlinedButton(onClick = ::check) { Text("再確認") }
            }
            is UpdateState.Failed, UpdateState.Unavailable -> OutlinedButton(onClick = ::check) { Text("再確認") }
            else -> Unit
        }
    }
}

@Composable
private fun Hint(text: String) {
    Text(text, fontSize = 12.sp, color = AgentColors.TextMedium, modifier = Modifier.padding(top = 4.dp))
}

/** `1964753` → `1.9 MB`（PWA の formatBytes と同じ）。 */
private fun formatBytes(size: Long): String =
    if (size < 1024 * 1024) "${maxOf(1, Math.round(size / 1024.0))} KB" else String.format("%.1f MB", size / (1024.0 * 1024.0))

@Composable
private fun Section(title: String, content: @Composable () -> Unit) {
    Divider()
    Column(Modifier.padding(vertical = 20.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text(title, fontSize = 15.sp, fontWeight = FontWeight.Bold)
        content()
    }
}
