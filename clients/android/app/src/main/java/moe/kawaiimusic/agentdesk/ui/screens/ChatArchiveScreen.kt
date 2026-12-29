package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import moe.kawaiimusic.agentdesk.data.Agent
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatReference
import moe.kawaiimusic.agentdesk.ui.Screen
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.StateText
import moe.kawaiimusic.agentdesk.util.archiveDayLabel
import moe.kawaiimusic.agentdesk.util.attempt
import moe.kawaiimusic.agentdesk.util.dayFromKey
import moe.kawaiimusic.agentdesk.util.defaultArchiveDay
import moe.kawaiimusic.agentdesk.util.epochMillisToDay
import moe.kawaiimusic.agentdesk.util.dayToEpochMillis
import java.time.LocalDate

/**
 * 過去の会話（読むだけ）。チャット欄は毎日 0 時に空になるので、前の日の発言は日付を選んでここで読む。
 * 日付は発言のある日だけを選べる（‹ › で前後の日へ、日付を押すとカレンダーから選ぶ）。
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChatArchiveScreen(
    gateway: AgentGateway,
    agent: Agent?,
    navigate: (Screen, LocalDate?) -> Unit,
    resolveUrl: (String) -> String,
    token: () -> String?,
) {
    // 発言のある日（新しい順）。
    var days by remember { mutableStateOf<List<String>>(emptyList()) }
    var day by remember { mutableStateOf<String?>(null) }
    var messages by remember { mutableStateOf<List<ChatMessage>>(emptyList()) }
    var loadingDays by remember { mutableStateOf(true) }
    var loadingMessages by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf("") }
    var picking by remember { mutableStateOf(false) }
    val listState = rememberLazyListState()

    LaunchedEffect(Unit) {
        try {
            attempt(onFailure = { error = "会話のある日を取得できません。" }) {
                days = gateway.listChatDays()
                day = defaultArchiveDay(days, LocalDate.now().toString())
            }
        } finally {
            loadingDays = false
        }
    }
    LaunchedEffect(day) {
        val target = day ?: return@LaunchedEffect
        loadingMessages = true
        error = ""
        try {
            attempt(onFailure = {
                messages = emptyList()
                error = "この日の会話を取得できません。"
            }) {
                messages = gateway.listChatMessages(target)
                listState.scrollToItem(0)
            }
        } finally {
            loadingMessages = false
        }
    }

    val index = day?.let { days.indexOf(it) } ?: -1
    // days は新しい順なので、前の日は index + 1、次の日は index - 1。
    val older = days.getOrNull(index + 1)
    val newer = if (index > 0) days[index - 1] else null
    val openReference: (ChatReference) -> Unit = { ref -> Screen.fromHref(ref.href)?.let { navigate(it, dayFromKey(ref.date)) } }

    Column(Modifier.fillMaxSize()) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.SpaceBetween,
        ) {
            IconButton(onClick = { day = older }, enabled = older != null) {
                Icon(Icons.AutoMirrored.Outlined.KeyboardArrowLeft, contentDescription = "前の日")
            }
            TextButton(onClick = { picking = true }, enabled = days.isNotEmpty()) {
                Icon(Icons.Outlined.CalendarMonth, contentDescription = null, modifier = Modifier.padding(end = 6.dp))
                Text(day?.let(::archiveDayLabel) ?: "日付を選ぶ", fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
            }
            IconButton(onClick = { day = newer }, enabled = newer != null) {
                Icon(Icons.AutoMirrored.Outlined.KeyboardArrowRight, contentDescription = "次の日")
            }
        }
        Divider()
        Box(Modifier.padding(horizontal = 16.dp)) {
            PageState(loadingDays || loadingMessages, error)
            if (!loadingDays && error.isEmpty() && days.isEmpty()) StateText("まだ会話がありません。")
        }
        ChatMessageList(
            messages = if (loadingMessages) emptyList() else messages,
            agent = agent,
            listState = listState,
            openReference = openReference,
            resolveUrl = resolveUrl,
            token = token,
            modifier = Modifier.weight(1f).fillMaxWidth(),
        )
    }

    if (picking) {
        val selectable = remember(days) { days.toSet() }
        val state = rememberDatePickerState(
            initialSelectedDateMillis = day?.let(::dayToEpochMillis),
            selectableDates = object : SelectableDates {
                override fun isSelectableDate(utcTimeMillis: Long): Boolean = epochMillisToDay(utcTimeMillis) in selectable
                override fun isSelectableYear(year: Int): Boolean = selectable.any { it.startsWith("$year-") }
            },
        )
        DatePickerDialog(
            onDismissRequest = { picking = false },
            confirmButton = {
                TextButton(
                    onClick = {
                        state.selectedDateMillis?.let { day = epochMillisToDay(it) }
                        picking = false
                    },
                    enabled = state.selectedDateMillis != null,
                ) { Text("表示") }
            },
            dismissButton = { TextButton(onClick = { picking = false }) { Text("キャンセル") } },
        ) {
            DatePicker(state = state, showModeToggle = false)
        }
    }
}
