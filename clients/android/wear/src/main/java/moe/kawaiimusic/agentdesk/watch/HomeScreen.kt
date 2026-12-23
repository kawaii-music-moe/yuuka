package moe.kawaiimusic.agentdesk.watch

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Forum
import androidx.compose.material.icons.filled.Mic
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.wear.compose.foundation.lazy.rememberScalingLazyListState
import androidx.wear.compose.material.Chip
import androidx.wear.compose.material.ChipColors
import androidx.wear.compose.material.ChipDefaults
import androidx.wear.compose.material.Icon
import androidx.wear.compose.material.MaterialTheme
import androidx.wear.compose.material.Text
import moe.kawaiimusic.agentdesk.wear.PhoneStatus
import moe.kawaiimusic.agentdesk.wear.WearPaths

/** ホーム。スマホの状態を出し、モードを選ぶ。 */
@Composable
internal fun HomeScreen(onOpen: (ChatMode) -> Unit) {
    val context = LocalContext.current
    val phone by WatchBus.phone.collectAsState()
    var unreachable by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        unreachable = !PhoneLink.send(context, WearPaths.STATUS_REQUEST)
    }
    ListScreen(rememberScalingLazyListState()) {
        item { Text("Yuuka", style = MaterialTheme.typography.title2) }
        item {
            Text(
                phoneStatusText(phone, unreachable),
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

/** スマホの状態の案内（使える状態なら、選択中のエージェントの名前）。`phone` は返事がまだなら null。 */
internal fun phoneStatusText(phone: PhoneStatus?, unreachable: Boolean): String = when {
    unreachable -> "スマホが見つかりません"
    phone == null -> "スマホに確認しています…"
    !phone.loggedIn -> "スマホのアプリでログインしてください"
    else -> phone.agentName ?: "エージェントが選ばれていません"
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
