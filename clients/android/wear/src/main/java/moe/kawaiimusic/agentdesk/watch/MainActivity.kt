package moe.kawaiimusic.agentdesk.watch

import android.Manifest
import android.app.Activity
import android.app.Application
import android.content.ActivityNotFoundException
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.speech.RecognizerIntent
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Forum
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Stop
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.wear.compose.foundation.lazy.ScalingLazyColumn
import androidx.wear.compose.foundation.lazy.ScalingLazyListScope
import androidx.wear.compose.foundation.lazy.ScalingLazyListState
import androidx.wear.compose.foundation.lazy.items
import androidx.wear.compose.foundation.lazy.rememberScalingLazyListState
import androidx.wear.compose.material.Button
import androidx.wear.compose.material.ButtonDefaults
import androidx.wear.compose.material.Chip
import androidx.wear.compose.material.ChipColors
import androidx.wear.compose.material.ChipDefaults
import androidx.wear.compose.material.CircularProgressIndicator
import androidx.wear.compose.material.CompactChip
import androidx.wear.compose.material.Icon
import androidx.wear.compose.material.MaterialTheme
import androidx.wear.compose.material.PositionIndicator
import androidx.wear.compose.material.Scaffold
import androidx.wear.compose.material.Text
import androidx.wear.compose.material.TimeText
import androidx.wear.compose.navigation.SwipeDismissableNavHost
import androidx.wear.compose.navigation.composable
import androidx.wear.compose.navigation.rememberSwipeDismissableNavController

/**
 * 時計の入口。2 つのモードを選ぶ:
 * - 話しかける（通知モード）: 音声で指示を送り、返事はスマホに通知する（スマホで読む）
 * - 会話する（会話モード）: 返事を時計に表示して読み上げ、続けて聞き取る
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme {
                WatchApp()
            }
        }
    }
}

private const val ROUTE_HOME = "home"

@Composable
private fun WatchApp() {
    NotificationPermission()
    val nav = rememberSwipeDismissableNavController()
    SwipeDismissableNavHost(navController = nav, startDestination = ROUTE_HOME) {
        composable(ROUTE_HOME) { HomeScreen(onOpen = { nav.navigate(it.name) }) }
        ChatMode.entries.forEach { mode ->
            composable(mode.name) { ChatScreen(mode) }
        }
    }
}

/** 返事・アラームの通知に要る許可（Wear OS 4 以降）。初回だけ尋ねる。 */
@Composable
private fun NotificationPermission() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val context = LocalContext.current
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    var asked by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!WatchNotifications.hasPermission(context) && !asked) {
            asked = true
            launcher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }
}

@Composable
private fun HomeScreen(onOpen: (ChatMode) -> Unit) {
    val context = LocalContext.current
    val phone by WatchBus.phone.collectAsState()
    var unreachable by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        unreachable = !PhoneLink.send(context, WearPaths.STATUS_REQUEST)
    }
    val status = when {
        unreachable -> "スマホが見つかりません"
        phone == null -> "スマホに確認しています…"
        phone?.loggedIn != true -> "スマホのアプリでログインしてください"
        else -> phone?.agentName ?: "エージェントが選ばれていません"
    }
    ListScreen(rememberScalingLazyListState()) {
        item { Text("Yuuka", style = MaterialTheme.typography.title2) }
        item {
            Text(
                status,
                style = MaterialTheme.typography.caption2,
                color = MaterialTheme.colors.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
        item {
            ModeChip("話しかける", "返事はスマホに通知", Icons.Filled.Mic, ChipDefaults.primaryChipColors()) {
                onOpen(ChatMode.Notify)
            }
        }
        item {
            ModeChip("会話する", "時計で返事を読み上げ", Icons.Filled.Forum, ChipDefaults.secondaryChipColors()) {
                onOpen(ChatMode.Conversation)
            }
        }
    }
}

@Composable
private fun ModeChip(label: String, secondaryLabel: String, icon: ImageVector, colors: ChipColors, onClick: () -> Unit) {
    Chip(
        onClick = onClick,
        label = { Text(label) },
        secondaryLabel = { Text(secondaryLabel) },
        icon = { Icon(icon, contentDescription = null, modifier = Modifier.size(ChipDefaults.IconSize)) },
        colors = colors,
        modifier = Modifier.fillMaxWidth(),
    )
}

/** 時刻とスクロール位置を出し、縦に並べる画面。 */
@Composable
private fun ListScreen(listState: ScalingLazyListState, content: ScalingLazyListScope.() -> Unit) {
    Scaffold(
        timeText = { TimeText() },
        positionIndicator = { PositionIndicator(scalingLazyListState = listState) },
    ) {
        ScalingLazyColumn(Modifier.fillMaxSize(), state = listState, content = content)
    }
}

private fun speechIntent(): Intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
    .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
    .putExtra(RecognizerIntent.EXTRA_LANGUAGE, "ja-JP")
    .putExtra(RecognizerIntent.EXTRA_PROMPT, "どうぞ")

@Composable
private fun ChatScreen(mode: ChatMode) {
    val app = LocalContext.current.applicationContext as Application
    val vm: WatchChatViewModel = viewModel(key = mode.name) { WatchChatViewModel(app, mode) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        if (result.resultCode == Activity.RESULT_OK) {
            vm.onRecognized(result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull())
        }
    }
    val startListening: () -> Unit = {
        vm.stopSpeaking()
        try {
            launcher.launch(speechIntent())
        } catch (_: ActivityNotFoundException) {
            vm.onRecognizerMissing()
        }
    }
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
    LaunchedEffect(shown.size, phase) {
        // 最新の発言と状態が見えるところまで送る。
        listState.animateScrollToItem(shown.size)
    }
    val busy = phase == Phase.Sending || phase == Phase.Waiting

    ListScreen(listState) {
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
                enabled = !busy,
                modifier = Modifier.size(ButtonDefaults.DefaultButtonSize),
            ) { Icon(Icons.Filled.Mic, contentDescription = "話す") }
        }
        if (mode == ChatMode.Conversation) {
            item {
                CompactChip(
                    onClick = { vm.autoListen = !vm.autoListen },
                    label = { Text(if (vm.autoListen) "続けて聞き取る: オン" else "続けて聞き取る: オフ") },
                    colors = ChipDefaults.secondaryChipColors(),
                )
            }
        }
    }
}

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
