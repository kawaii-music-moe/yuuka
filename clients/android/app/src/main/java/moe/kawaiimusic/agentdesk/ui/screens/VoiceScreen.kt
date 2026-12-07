package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.Mic
import androidx.compose.material.icons.outlined.MoreHoriz
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.RecordVoiceOver
import androidx.compose.material.icons.outlined.Stop
import androidx.compose.material3.Button
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import moe.kawaiimusic.agentdesk.ui.Screen
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.MICROPHONE_DENIED_MESSAGE
import moe.kawaiimusic.agentdesk.ui.components.MarkdownContent
import moe.kawaiimusic.agentdesk.ui.components.SectionTitle
import moe.kawaiimusic.agentdesk.ui.components.SelectField
import moe.kawaiimusic.agentdesk.ui.components.rememberWithMicrophone
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.voice.DEFAULT_CAPTION
import moe.kawaiimusic.agentdesk.voice.EngineStatus
import moe.kawaiimusic.agentdesk.voice.SPEEDS
import moe.kawaiimusic.agentdesk.voice.describeCurrentVoice
import moe.kawaiimusic.agentdesk.voice.describeEngine
import moe.kawaiimusic.agentdesk.voice.usesIrodori
import moe.kawaiimusic.agentdesk.voice.voiceSummary

@Composable
fun VoiceScreen(viewModel: VoiceViewModel, navigate: (Screen) -> Unit) {
    var permissionError by remember { mutableStateOf("") }
    val withMicrophone = rememberWithMicrophone { permissionError = MICROPHONE_DENIED_MESSAGE }
    DisposableEffect(Unit) { onDispose { viewModel.pause() } }

    val phaseText = when (viewModel.phase) {
        VoicePhase.Idle -> if (viewModel.canListen) "マイクを押して話しかけてください" else "下の欄に入力して送信してください"
        VoicePhase.Listening -> "聞いています…（もう一度押すと送ります）"
        VoicePhase.Thinking -> if (viewModel.slow) "考えています（時間がかかっています）…" else "考えています…"
        VoicePhase.Speaking -> "話しています（押すと止めて、次を聞きます）"
    }
    val engine = viewModel.engine
    val voiceName = viewModel.agentVoice?.voice?.name ?: "既定の声"

    ScreenColumn {
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
            Text(
                "チャットの履歴",
                fontSize = 13.sp,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.clickable { navigate(Screen.Chat) }.padding(bottom = 12.dp),
            )
        }

        // 読み上げの準備（Irodori の声で読めないときだけ目立たせる）
        if (!engine.usesIrodori && engine != EngineStatus.Checking) {
            Text(
                describeEngine(engine),
                fontSize = 13.sp,
                color = AgentColors.TextMedium,
                modifier = Modifier
                    .fillMaxWidth()
                    .background(AgentColors.PrimarySoft)
                    .padding(12.dp),
            )
        }

        // 会話
        Column(Modifier.fillMaxWidth().padding(vertical = 24.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(10.dp)) {
            val enabled = viewModel.phase != VoicePhase.Thinking && (viewModel.canListen || viewModel.phase == VoicePhase.Speaking)
            FilledIconButton(
                onClick = {
                    permissionError = ""
                    if (viewModel.phase == VoicePhase.Idle) withMicrophone { viewModel.onMic() } else viewModel.onMic()
                },
                enabled = enabled,
                modifier = Modifier.size(96.dp),
                shape = CircleShape,
                colors = IconButtonDefaults.filledIconButtonColors(
                    containerColor = if (viewModel.phase == VoicePhase.Listening) AgentColors.Error else MaterialTheme.colorScheme.primary,
                ),
            ) {
                Icon(
                    when (viewModel.phase) {
                        VoicePhase.Speaking -> Icons.Outlined.Stop
                        VoicePhase.Thinking -> Icons.Outlined.MoreHoriz
                        else -> Icons.Outlined.Mic
                    },
                    contentDescription = phaseText,
                    modifier = Modifier.size(40.dp),
                )
            }
            Text(phaseText, fontSize = 14.sp, textAlign = TextAlign.Center)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Icon(Icons.Outlined.RecordVoiceOver, contentDescription = null, tint = AgentColors.TextMedium, modifier = Modifier.size(16.dp))
                Text(describeCurrentVoice(engine, voiceName), fontSize = 12.sp, color = AgentColors.TextMedium)
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Switch(checked = viewModel.handsFree, onCheckedChange = viewModel::updateHandsFree)
                Text("ハンズフリー", fontSize = 13.sp)
            }
            ErrorText(viewModel.error.ifEmpty { permissionError })
        }

        if (!viewModel.canListen) {
            Text("この端末は音声入力に対応していません。文字で送ると、返答を読み上げます。", fontSize = 12.sp, color = AgentColors.TextMedium)
            Row(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(viewModel.typed, { viewModel.typed = it }, placeholder = { Text("メッセージ") }, singleLine = true, modifier = Modifier.weight(1f))
                Button(onClick = viewModel::sendTyped, enabled = viewModel.typed.isNotBlank() && viewModel.phase != VoicePhase.Thinking) {
                    Icon(Icons.AutoMirrored.Outlined.Send, contentDescription = null, modifier = Modifier.size(18.dp))
                    Text("送信", modifier = Modifier.padding(start = 4.dp))
                }
            }
        }

        if (viewModel.heard.isNotEmpty() || viewModel.reply != null) {
            Column(Modifier.fillMaxWidth().padding(bottom = 20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (viewModel.heard.isNotEmpty()) Bubble("あなた", user = true) { Text(viewModel.heard, fontSize = 14.sp) }
                viewModel.reply?.let { reply -> Bubble("エージェント", user = false) { MarkdownContent(reply.content) } }
            }
        }

        // 声（Irodori の声で読めるときだけ）。声はエージェントごとに管理画面で作って選ぶ。
        if (engine.usesIrodori) {
            Panel {
                SectionTitle("声")
                Column(
                    Modifier
                        .fillMaxWidth()
                        .border(1.dp, AgentColors.PrimaryBorder, RoundedCornerShape(4.dp))
                        .background(AgentColors.PrimarySoft, RoundedCornerShape(4.dp))
                        .padding(12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(voiceName, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    Text(viewModel.agentVoice?.voice?.let(::voiceSummary) ?: DEFAULT_CAPTION, fontSize = 12.sp, color = AgentColors.TextMedium)
                    OutlinedButton(onClick = viewModel::preview, enabled = viewModel.canPreview) {
                        Icon(Icons.Outlined.PlayArrow, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text("試しに聞く", modifier = Modifier.padding(start = 4.dp))
                    }
                }
                Text(
                    "声はエージェントごとに決まっています。声を作る・変えるのは管理画面の「Bot設定 › 声」です（Bot のオーナーだけ）。",
                    fontSize = 12.sp,
                    color = AgentColors.TextMedium,
                )
                ErrorText(viewModel.voiceError)
            }
        }

        // 読み上げの設定
        Panel {
            SectionTitle("読み上げの設定")
            SelectField(
                "話す速さ",
                SPEEDS.firstOrNull { it.first == viewModel.speed } ?: SPEEDS[2],
                SPEEDS,
                { viewModel.updateSpeed(it.first) },
                Modifier.fillMaxWidth(),
                display = { it.second },
            )
            Text(describeEngine(engine), fontSize = 12.sp, color = AgentColors.TextMedium)
            viewModel.stats?.let { stats ->
                Text(
                    "前回の読み上げ: 最初の音まで ${"%.1f".format(stats.firstAudioMs / 1000.0)} 秒・音声 ${"%.1f".format(stats.audioSec)} 秒",
                    fontSize = 12.sp,
                    color = AgentColors.TextMedium,
                )
            }
        }
    }
}

@Composable
private fun Panel(content: @Composable () -> Unit) {
    Column(
        Modifier
            .padding(bottom = 20.dp)
            .fillMaxWidth()
            .border(1.dp, AgentColors.Line, RoundedCornerShape(4.dp))
            .background(AgentColors.Surface1, RoundedCornerShape(4.dp))
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) { content() }
}

@Composable
private fun Bubble(who: String, user: Boolean, content: @Composable () -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .background(if (user) AgentColors.PrimarySoft else Color.Transparent, RoundedCornerShape(4.dp))
            .border(1.dp, if (user) AgentColors.PrimaryBorder else AgentColors.Line, RoundedCornerShape(4.dp))
            .padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(who, fontSize = 11.sp, color = AgentColors.TextMedium, fontWeight = FontWeight.Bold)
        content()
    }
}
