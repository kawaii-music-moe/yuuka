package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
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
import moe.kawaiimusic.agentdesk.data.Agent
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.AgentStore
import moe.kawaiimusic.agentdesk.data.AgentSettings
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
fun SettingsScreen(gateway: AgentGateway, agents: AgentStore) {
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
        Section("ペルソナ") {
            OutlinedTextField(
                current.persona,
                { settings = current.copy(persona = it) },
                label = { Text("エージェントの口調・振る舞い") },
                modifier = Modifier.fillMaxWidth().heightIn(min = 200.dp),
            )
        }
        Section("エージェント") {
            // 切り替えは保存ボタンを待たずに即時反映する（画面が作り直され、新しいエージェントの設定を読み直す）。
            val list = agents.agents
            val options = list.ifEmpty { listOf(Agent(agents.selectedId, agents.selectedId)) }
            SelectField(
                "使用するエージェント",
                options.firstOrNull { it.id == agents.selectedId } ?: options.first(),
                options,
                { agents.select(it.id) },
                Modifier.fillMaxWidth(),
                display = { it.name },
                enabled = list.size >= 2,
            )
            Text(
                "切り替えるとすぐに反映され、チャットや Todo などはそのエージェントのデータになります。選択はこの端末だけに保存されます。",
                fontSize = 12.sp,
                color = AgentColors.TextMedium,
            )
        }
        Section("この端末") { DeviceSection() }
    }
}

@Composable
private fun Section(title: String, content: @Composable () -> Unit) {
    Divider()
    Column(Modifier.padding(vertical = 20.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Text(title, fontSize = 15.sp, fontWeight = FontWeight.Bold)
        content()
    }
}
