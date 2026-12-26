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
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.wear.compose.foundation.lazy.rememberScalingLazyListState
import androidx.wear.compose.material.Chip
import androidx.wear.compose.material.ChipColors
import androidx.wear.compose.material.ChipDefaults
import androidx.wear.compose.material.CompactChip
import androidx.wear.compose.material.Icon
import androidx.wear.compose.material.MaterialTheme
import androidx.wear.compose.material.Text
import kotlinx.coroutines.delay
import moe.kawaiimusic.agentdesk.wear.PhoneStatus
import moe.kawaiimusic.agentdesk.wear.WearPaths

/** 状態の問い合わせに、スマホからの返事を待つ時間（スマホは 8 秒以内に答える）。 */
private const val PHONE_REPLY_WAIT_MS = 10_000L

/** ホーム。スマホの状態を出し、モードを選ぶ。 */
@Composable
internal fun HomeScreen(onOpen: (ChatMode) -> Unit) {
    val context = LocalContext.current
    val phone by WatchBus.phone.collectAsState()
    var check by remember { mutableStateOf(PhoneCheck.Asking) }
    var attempt by remember { mutableIntStateOf(0) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    // 画面に戻るたびに問い合わせる（離れている間に、スマホからの知らせを受け損ねていることがあるため）。
    LaunchedEffect(attempt, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            check = PhoneCheck.Asking
            if (PhoneLink.send(context, WearPaths.STATUS_REQUEST)) {
                delay(PHONE_REPLY_WAIT_MS)
                check = PhoneCheck.TimedOut
            } else {
                check = PhoneCheck.Unreachable
            }
        }
    }
    // スマホから知らせが届いたら、「見つかりません」の表示をやめる。
    LaunchedEffect(phone) {
        if (phone != null && check == PhoneCheck.Unreachable) check = PhoneCheck.Asking
    }
    val summary = phoneSummary(phone, check)
    ListScreen(rememberScalingLazyListState()) {
        item { Text("Yuuka", style = MaterialTheme.typography.title2) }
        item {
            Text(
                summary.text,
                style = MaterialTheme.typography.caption2,
                color = MaterialTheme.colors.onSurfaceVariant,
                textAlign = TextAlign.Center,
            )
        }
        if (summary.canRetry) {
            item {
                CompactChip(
                    onClick = {
                        WatchBus.forgetPhone()
                        attempt++
                    },
                    label = { Text("もう一度確認") },
                    colors = ChipDefaults.secondaryChipColors(),
                )
            }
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

/** スマホへの状態の問い合わせの進み具合。 */
internal enum class PhoneCheck {
    /** 問い合わせて、返事を待っている。 */
    Asking,

    /** スマホに届けられなかった。 */
    Unreachable,

    /** 返事を待つ時間が過ぎた（返事が来たかどうかは `phone` で分かる）。 */
    TimedOut,
}

/** ホームに出すスマホの状態。[canRetry] なら、問い合わせ直すボタンを付ける。 */
internal data class PhoneSummary(val text: String, val canRetry: Boolean)

/** スマホの状態の案内（使える状態なら、選択中のエージェントの名前）。`phone` は返事がまだなら null。 */
internal fun phoneSummary(phone: PhoneStatus?, check: PhoneCheck): PhoneSummary = when {
    check == PhoneCheck.Unreachable -> PhoneSummary("スマホが見つかりません", canRetry = true)
    phone == null && check == PhoneCheck.TimedOut -> PhoneSummary("スマホから返事がありません", canRetry = true)
    phone == null -> PhoneSummary("スマホに確認しています…", canRetry = false)
    !phone.loggedIn -> PhoneSummary("スマホのアプリでログインしてください", canRetry = true)
    phone.agentUnknown == true -> PhoneSummary("エージェントを確認できませんでした", canRetry = true)
    phone.agentName == null -> PhoneSummary("エージェントが選ばれていません", canRetry = true)
    else -> PhoneSummary(phone.agentName, canRetry = false)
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
