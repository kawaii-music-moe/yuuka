package moe.kawaiimusic.agentdesk.ui.screens

import android.Manifest
import android.content.pm.PackageManager
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.Send
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.BookmarkAdd
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Mic
import androidx.compose.material.icons.outlined.MoreHoriz
import androidx.compose.material.icons.outlined.PersonAdd
import androidx.compose.material.icons.outlined.PlayArrow
import androidx.compose.material.icons.outlined.RecordVoiceOver
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Stop
import androidx.compose.material.icons.outlined.UploadFile
import androidx.compose.material3.Button
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Tab
import androidx.compose.material3.TabRow
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.core.content.ContextCompat
import moe.kawaiimusic.agentdesk.data.Voice
import moe.kawaiimusic.agentdesk.ui.Screen
import moe.kawaiimusic.agentdesk.ui.components.ConfirmDialog
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.MarkdownContent
import moe.kawaiimusic.agentdesk.ui.components.SectionTitle
import moe.kawaiimusic.agentdesk.ui.components.SelectField
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.describeLocalFile
import moe.kawaiimusic.agentdesk.voice.DESIGNED_VOICE
import moe.kawaiimusic.agentdesk.voice.EngineStatus
import moe.kawaiimusic.agentdesk.voice.SPEEDS
import moe.kawaiimusic.agentdesk.voice.describeCurrentVoice
import moe.kawaiimusic.agentdesk.voice.describeEngine
import moe.kawaiimusic.agentdesk.voice.usable
import moe.kawaiimusic.agentdesk.voice.usesIrodori
import moe.kawaiimusic.agentdesk.voice.voiceSummary

/** RECORD_AUDIO を許可してもらってから `action` を実行する。 */
@Composable
private fun rememberWithMicrophone(onDenied: () -> Unit): ((() -> Unit) -> Unit) {
    val context = LocalContext.current
    var pending by remember { mutableStateOf<(() -> Unit)?>(null) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val action = pending
        pending = null
        if (granted) action?.invoke() else onDenied()
    }
    return { action ->
        if (ContextCompat.checkSelfPermission(context, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
            action()
        } else {
            pending = action
            launcher.launch(Manifest.permission.RECORD_AUDIO)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun VoiceScreen(viewModel: VoiceViewModel, navigate: (Screen) -> Unit) {
    var permissionError by remember { mutableStateOf("") }
    val withMicrophone = rememberWithMicrophone { permissionError = "マイクの使用が許可されていません。設定でマイクを許可してください。" }
    var confirmDelete by remember { mutableStateOf<Voice?>(null) }
    DisposableEffect(Unit) { onDispose { viewModel.pause() } }

    val phaseText = when (viewModel.phase) {
        VoicePhase.Idle -> if (viewModel.canListen) "マイクを押して話しかけてください" else "下の欄に入力して送信してください"
        VoicePhase.Listening -> "聞いています…（もう一度押すと送ります）"
        VoicePhase.Thinking -> if (viewModel.slow) "考えています（時間がかかっています）…" else "考えています…"
        VoicePhase.Speaking -> "話しています（押すと止めて、次を聞きます）"
    }
    val engine = viewModel.engine
    val voiceName = viewModel.selectedSavedVoice?.name ?: "特徴から作る声（声 ${viewModel.voiceSeed + 1}）"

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

        // 声（Irodori の声で読めるときだけ）
        if (engine.usesIrodori) {
            Panel {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    SectionTitle("声", Modifier.weight(1f))
                    OutlinedButton(onClick = viewModel::openCreate) {
                        Icon(Icons.Outlined.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text("声を作る", modifier = Modifier.padding(start = 4.dp))
                    }
                }
                VoiceOption(
                    selected = viewModel.selectedVoice == DESIGNED_VOICE,
                    name = "特徴から作る声",
                    summary = "${viewModel.designCaption}・声 ${viewModel.voiceSeed + 1}",
                    enabled = true,
                    onSelect = { viewModel.selectVoice(DESIGNED_VOICE) },
                ) {
                    OutlinedButton(onClick = viewModel::preview, enabled = viewModel.canPreview) {
                        Icon(Icons.Outlined.PlayArrow, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text("試しに聞く", modifier = Modifier.padding(start = 4.dp))
                    }
                }
                if (viewModel.savedVoices.isNotEmpty()) {
                    Text("保存した声（あなただけが、ほかの端末からも使えます）", fontSize = 12.sp, color = AgentColors.TextMedium, modifier = Modifier.padding(top = 8.dp))
                }
                viewModel.savedVoices.forEach { voice ->
                    VoiceOption(
                        selected = viewModel.selectedVoice == voice.id,
                        name = voice.name,
                        summary = voiceSummary(voice),
                        enabled = usable(voice),
                        onSelect = { viewModel.selectVoice(voice.id) },
                    ) {
                        CommitField("名前", voice.name, 40) { viewModel.renameVoice(voice, it) }
                        CommitField("話し方の指定（任意・例: 明るく、少し早口で）", voice.caption, 200) { viewModel.saveVoiceStyle(voice, it) }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedButton(onClick = viewModel::preview, enabled = viewModel.canPreview) {
                                Icon(Icons.Outlined.PlayArrow, contentDescription = null, modifier = Modifier.size(18.dp))
                                Text("試しに聞く", modifier = Modifier.padding(start = 4.dp))
                            }
                            TextButton(onClick = { confirmDelete = voice }) {
                                Icon(Icons.Outlined.Delete, contentDescription = null, modifier = Modifier.size(18.dp))
                                Text("削除", modifier = Modifier.padding(start = 4.dp))
                            }
                        }
                    }
                }
                ErrorText(viewModel.voicesError)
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

    if (viewModel.createOpen) CreateVoiceDialog(viewModel, withMicrophone)

    confirmDelete?.let { voice ->
        ConfirmDialog(
            message = "「${voice.name}」を削除しますか？（ほかの端末からも消えます）",
            confirmLabel = "削除",
            onConfirm = {
                confirmDelete = null
                viewModel.removeVoice(voice)
            },
            onDismiss = { confirmDelete = null },
        )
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

@Composable
private fun VoiceOption(
    selected: Boolean,
    name: String,
    summary: String,
    enabled: Boolean,
    onSelect: () -> Unit,
    details: @Composable () -> Unit,
) {
    Column(
        Modifier
            .fillMaxWidth()
            .border(BorderStroke(1.dp, if (selected) AgentColors.PrimaryBorder else AgentColors.Line), RoundedCornerShape(4.dp))
            .background(if (selected) AgentColors.PrimarySoft else Color.Transparent, RoundedCornerShape(4.dp))
            .padding(horizontal = 8.dp, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(
            Modifier.fillMaxWidth().clickable(enabled = enabled, onClick = onSelect),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            RadioButton(selected = selected, onClick = onSelect, enabled = enabled)
            Column(Modifier.weight(1f)) {
                Text(name, fontSize = 14.sp, fontWeight = FontWeight.Bold, color = if (enabled) AgentColors.TextHigh else AgentColors.TextMedium)
                Text(summary, fontSize = 12.sp, color = AgentColors.TextMedium)
            }
        }
        if (selected) Column(Modifier.padding(start = 8.dp, bottom = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { details() }
    }
}

/** 入力を確定（フォーカスを外す・完了キー）したときだけ保存する欄（PWA の `@change`）。 */
@Composable
private fun CommitField(label: String, value: String, maxLength: Int, onCommit: (String) -> Unit) {
    var text by remember(value) { mutableStateOf(value) }
    var focused by remember { mutableStateOf(false) }
    OutlinedTextField(
        text,
        { if (it.length <= maxLength) text = it },
        label = { Text(label) },
        singleLine = true,
        modifier = Modifier.fillMaxWidth().onFocusChanged { state ->
            if (focused && !state.isFocused) onCommit(text)
            focused = state.isFocused
        },
    )
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CreateVoiceDialog(viewModel: VoiceViewModel, withMicrophone: ((() -> Unit) -> Unit)) {
    val context = LocalContext.current
    val pickFile = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) viewModel.pickSampleFile(uri, describeLocalFile(context.contentResolver, uri).name)
    }
    Dialog(onDismissRequest = viewModel::closeCreate) {
        Column(
            Modifier
                .fillMaxWidth()
                .background(AgentColors.Surface1, RoundedCornerShape(8.dp))
                .verticalScroll(rememberScrollState())
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("声を作る", fontSize = 18.sp, fontWeight = FontWeight.Bold)
            TabRow(selectedTabIndex = viewModel.createMode.ordinal, containerColor = Color.Transparent) {
                Tab(selected = viewModel.createMode == CreateMode.Design, onClick = { viewModel.switchCreateMode(CreateMode.Design) }, text = { Text("特徴から作る") })
                Tab(selected = viewModel.createMode == CreateMode.Sample, onClick = { viewModel.switchCreateMode(CreateMode.Sample) }, text = { Text("声のサンプルから作る") })
            }
            if (viewModel.createMode == CreateMode.Design) {
                OutlinedTextField(
                    viewModel.caption,
                    { if (it.length <= 200) viewModel.updateCaption(it) },
                    label = { Text("どんな声にするか") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = viewModel::preview, enabled = viewModel.canPreview) {
                        Icon(Icons.Outlined.PlayArrow, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text("試しに聞く", modifier = Modifier.padding(start = 4.dp))
                    }
                    OutlinedButton(onClick = viewModel::nextVoice, enabled = viewModel.canPreview) {
                        Icon(Icons.Outlined.Refresh, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text("別の声にする", modifier = Modifier.padding(start = 4.dp))
                    }
                    Text("声 ${viewModel.voiceSeed + 1}", fontSize = 12.sp, color = AgentColors.TextMedium, modifier = Modifier.align(Alignment.CenterVertically))
                }
                Button(onClick = viewModel::saveDesigned, enabled = !viewModel.savingDesigned) {
                    Icon(Icons.Outlined.BookmarkAdd, contentDescription = null, modifier = Modifier.size(18.dp))
                    Text(if (viewModel.savingDesigned) "保存しています…" else "この声を保存", modifier = Modifier.padding(start = 4.dp))
                }
            } else {
                Text(
                    "1 人だけがはっきり話している 10〜30 秒の音声がおすすめです。サンプルの音声そのものは保存せず、声の特徴だけを保存します（あなただけが、ほかの端末からも使えます）。本人の同意がない声は使わないでください。",
                    fontSize = 12.sp,
                    color = AgentColors.TextMedium,
                )
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(onClick = { pickFile.launch("audio/*") }, enabled = !viewModel.isRecording) {
                        Icon(Icons.Outlined.UploadFile, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text("音声ファイルを選ぶ", modifier = Modifier.padding(start = 4.dp))
                    }
                    OutlinedButton(onClick = { if (viewModel.isRecording) viewModel.toggleRecording() else withMicrophone { viewModel.toggleRecording() } }) {
                        Icon(if (viewModel.isRecording) Icons.Outlined.Stop else Icons.Outlined.Mic, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text(
                            if (viewModel.isRecording) "録音を止める（${viewModel.recordingElapsed} / ${viewModel.recordingLimit} 秒）" else "録音する",
                            modifier = Modifier.padding(start = 4.dp),
                        )
                    }
                }
                viewModel.sample?.let { sample ->
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text("${viewModel.sampleSource}・${"%.1f".format(sample.seconds)} 秒", fontSize = 13.sp, modifier = Modifier.weight(1f))
                        TextButton(onClick = viewModel::playSample) {
                            Icon(Icons.Outlined.PlayArrow, contentDescription = null, modifier = Modifier.size(18.dp))
                            Text("聞く", modifier = Modifier.padding(start = 4.dp))
                        }
                    }
                    OutlinedTextField(viewModel.sampleName, { if (it.length <= 40) viewModel.sampleName = it }, label = { Text("名前") }, singleLine = true, modifier = Modifier.fillMaxWidth())
                    OutlinedTextField(
                        viewModel.sampleCaption,
                        { viewModel.sampleCaption = it },
                        label = { Text("話し方の指定（任意・空ならサンプルの話し方に近づけます）") },
                        placeholder = { Text("例: 明るく、少し早口で") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Button(onClick = viewModel::createFromSample, enabled = !viewModel.cloning) {
                        Icon(Icons.Outlined.PersonAdd, contentDescription = null, modifier = Modifier.size(18.dp))
                        Text(if (viewModel.cloning) "声を作っています…" else "この声を作る", modifier = Modifier.padding(start = 4.dp))
                    }
                }
                ErrorText(viewModel.sampleError)
            }
            ErrorText(viewModel.createError)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                OutlinedButton(onClick = viewModel::closeCreate) { Text("閉じる") }
            }
        }
    }
}
