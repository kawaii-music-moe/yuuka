package moe.kawaiimusic.agentdesk.watch

import android.app.Activity
import android.app.Application
import android.content.ActivityNotFoundException
import android.content.Intent
import android.speech.RecognizerIntent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Stop
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.wear.compose.foundation.lazy.items
import androidx.wear.compose.foundation.lazy.rememberScalingLazyListState
import androidx.wear.compose.material.Button
import androidx.wear.compose.material.ButtonDefaults
import androidx.wear.compose.material.ChipDefaults
import androidx.wear.compose.material.CircularProgressIndicator
import androidx.wear.compose.material.CompactChip
import androidx.wear.compose.material.Icon
import androidx.wear.compose.material.MaterialTheme
import androidx.wear.compose.material.Text

/** 音声で話しかける画面。会話モードではこれまでの発言を並べ、通知モードでは最後の指示だけを出す。 */
@Composable
internal fun ChatScreen(mode: ChatMode) {
    val app = LocalContext.current.applicationContext as Application
    val vm: WatchChatViewModel = viewModel(key = mode.name) { WatchChatViewModel(app, mode) }
    val startListening = rememberSpeechInput(vm)
    // 開いたらすぐ聞き取る（時計では手早く話せるように）。戻ってきたとき・回転では繰り返さない。
    var opened by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!opened) {
            opened = true
            startListening()
        }
    }
    LaunchedEffect(vm) { vm.listenRequests.collect { startListening() } }

    val phase = vm.phase
    val shown = if (mode == ChatMode.Conversation) vm.turns.toList() else vm.turns.takeLast(1)
    val listState = rememberScalingLazyListState()
    // 話しかける相手（スマホで切り替えると変わる）。
    val phone by WatchBus.phone.collectAsState()
    val agentName = phone?.agentName
    val headerCount = if (agentName != null) 1 else 0
    LaunchedEffect(shown.size, phase, headerCount) {
        // 最新の発言と状態が見えるところまで送る。
        listState.animateScrollToItem(headerCount + shown.size)
    }

    ListScreen(listState) {
        if (agentName != null) {
            item {
                Text(
                    agentName,
                    style = MaterialTheme.typography.caption2,
                    color = MaterialTheme.colors.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }
        }
        if (shown.isEmpty()) {
            item {
                Text(
                    if (mode == ChatMode.Notify) "話しかけた指示をスマホのエージェントへ送ります" else "時計でエージェントと会話します",
                    style = MaterialTheme.typography.caption2,
                    textAlign = TextAlign.Center,
                )
            }
        }
        items(shown) { turn -> TurnText(turn) }
        item { PhaseRow(phase, onStopSpeaking = vm::stopSpeaking) }
        item {
            Button(
                onClick = startListening,
                enabled = !phase.busy,
                modifier = Modifier.size(ButtonDefaults.DefaultButtonSize),
            ) { Icon(Icons.Filled.Mic, contentDescription = "話す") }
        }
        if (mode == ChatMode.Conversation) {
            item {
                CompactChip(
                    onClick = vm::toggleAutoListen,
                    label = { Text(if (vm.autoListen) "続けて聞き取る: オン" else "続けて聞き取る: オフ") },
                    colors = ChipDefaults.secondaryChipColors(),
                )
            }
        }
    }
}

/** 音声入力を開く関数を返す。聞き取った文は [vm] へ渡す。 */
@Composable
private fun rememberSpeechInput(vm: WatchChatViewModel): () -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        if (result.resultCode == Activity.RESULT_OK) {
            vm.onRecognized(result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull())
        }
    }
    return {
        vm.stopSpeaking()
        try {
            launcher.launch(speechIntent())
        } catch (_: ActivityNotFoundException) {
            vm.onRecognizerMissing()
        }
    }
}

private fun speechIntent(): Intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
    .putExtra(RecognizerIntent.EXTRA_LANGUAGE, "ja-JP")
    .putExtra(RecognizerIntent.EXTRA_PROMPT, "どうぞ")

@Composable
private fun TurnText(turn: Turn) {
    if (turn.fromUser) {
        Text(
            "「${turn.text}」",
            color = MaterialTheme.colors.primary,
            style = MaterialTheme.typography.body2,
            textAlign = TextAlign.Center,
            modifier = Modifier.fillMaxWidth(),
        )
    } else {
        Column(Modifier.fillMaxWidth().padding(vertical = 2.dp)) {
            turn.speaker?.let {
                Text(it, style = MaterialTheme.typography.caption3, color = MaterialTheme.colors.onSurfaceVariant)
            }
            Text(displayText(turn.text), style = MaterialTheme.typography.body2)
        }
    }
}

@Composable
private fun PhaseRow(phase: Phase, onStopSpeaking: () -> Unit) {
    when (phase) {
        Phase.Idle -> Unit
        Phase.Sending -> Progress("スマホへ送っています…")
        Phase.Waiting -> Progress("考えています…")
        Phase.Speaking -> CompactChip(
            onClick = onStopSpeaking,
            label = { Text("読み上げを止める") },
            icon = { Icon(Icons.Filled.Stop, contentDescription = null, modifier = Modifier.size(ChipDefaults.SmallIconSize)) },
            colors = ChipDefaults.secondaryChipColors(),
        )
        is Phase.Sent -> PhaseMessage(phase.message)
        is Phase.Failed -> PhaseMessage(phase.message, color = MaterialTheme.colors.error)
    }
}

@Composable
private fun PhaseMessage(message: String, color: Color = Color.Unspecified) {
    Text(message, style = MaterialTheme.typography.caption1, color = color, textAlign = TextAlign.Center)
}

@Composable
private fun Progress(label: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp)
        Text(label, style = MaterialTheme.typography.caption1)
    }
}
