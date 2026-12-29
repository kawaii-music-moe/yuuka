package moe.kawaiimusic.agentdesk.ui.screens

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowLeft
import androidx.compose.material.icons.automirrored.outlined.KeyboardArrowRight
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.ArrowDropDown
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedIconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.CalendarEvent
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.CalendarView
import moe.kawaiimusic.agentdesk.util.agendaDays
import moe.kawaiimusic.agentdesk.util.containsToday
import moe.kawaiimusic.agentdesk.util.periodLabel
import moe.kawaiimusic.agentdesk.util.shiftAnchor
import moe.kawaiimusic.agentdesk.util.startOfMonth
import moe.kawaiimusic.agentdesk.util.visibleDays
import java.time.LocalDate
import java.time.LocalDateTime

/** 月・週の格子を出す画面幅（PWA の 640px）。狭い画面は日ごとの一覧（アジェンダ）にする。 */
private val WIDE_LAYOUT = 640.dp

@Composable
fun CalendarScreen(gateway: AgentGateway, initialDate: LocalDate? = null) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("calendar", Context.MODE_PRIVATE) }
    val now = rememberCurrentMinute()
    val today = now.toLocalDate()
    var viewKey by rememberSaveable { mutableStateOf(CalendarView.fromKey(prefs.getString("view", null)).key) }
    val view = CalendarView.fromKey(viewKey)
    // 表示の基準日。月表示はこの日を含む月、週表示はこの日を含む週（日曜始まり）、日表示はこの日。
    // チャットのカードから開いたときは、その予定の日に合わせる。
    var anchor by rememberSaveable { mutableStateOf(initialDate ?: today) }
    var events by remember { mutableStateOf<List<CalendarEvent>>(emptyList()) }
    val page = remember { PageLoad() }
    // 予定追加フォームを開く日時（空なら閉じている）。日付だけなら 9 時、日時ならその時刻から。
    var adding by remember { mutableStateOf("") }
    val days = remember(view, anchor) { visibleDays(view, anchor) }
    val isCurrentPeriod = containsToday(view, anchor, today)

    // 素早く期間を移動したときは、最新の読み込みだけが反映される（前の読み込みは取り消す）。
    LaunchedEffect(view, anchor) {
        page.load("カレンダーを取得できません。") {
            events = gateway.listCalendarEvents(days.first().toString(), days.last().toString())
        }
    }

    fun setView(next: CalendarView) {
        viewKey = next.key
        prefs.edit().putString("view", next.key).apply()
    }

    fun showDay(day: LocalDate) {
        anchor = day
        setView(CalendarView.Day)
    }

    // 既定は表示中の期間に今日があれば今日、なければ期間の最初の日。
    fun openAdd(target: String? = null) {
        adding = target ?: when {
            isCurrentPeriod -> today
            view == CalendarView.Month -> startOfMonth(anchor)
            else -> anchor
        }.toString()
    }

    ScreenColumn {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(periodLabel(view, anchor), fontSize = 18.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            ViewMenu(view, ::setView)
        }
        Row(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 14.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            OutlinedIconButton(onClick = { anchor = shiftAnchor(view, anchor, -1) }) {
                Icon(Icons.AutoMirrored.Outlined.KeyboardArrowLeft, contentDescription = "前へ")
            }
            OutlinedButton(onClick = { anchor = today }, enabled = !isCurrentPeriod) { Text("今日") }
            OutlinedIconButton(onClick = { anchor = shiftAnchor(view, anchor, 1) }) {
                Icon(Icons.AutoMirrored.Outlined.KeyboardArrowRight, contentDescription = "次へ")
            }
            Spacer(Modifier.weight(1f))
            Button(onClick = { openAdd() }) {
                Icon(Icons.Outlined.Add, contentDescription = null, modifier = Modifier.size(18.dp))
                Text("予定を追加", modifier = Modifier.padding(start = 4.dp))
            }
        }
        PageState(page.loading, page.error)
        if (!page.loading && page.error.isEmpty()) {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val wide = maxWidth >= WIDE_LAYOUT
                when {
                    view == CalendarView.Month && wide ->
                        MonthGrid(anchor, events, today, onAdd = { openAdd(it.toString()) }, onSelectDay = ::showDay)
                    view == CalendarView.Day || wide ->
                        TimeGrid(days, events, now, showHeader = view == CalendarView.Week, onAdd = { openAdd(it) }, onSelectDay = ::showDay)
                    else -> {
                        val agenda = remember(view, anchor, events, today) { agendaDays(view, anchor, events, today) }
                        Agenda(agenda, today, onAdd = { openAdd(it.toString()) }, onSelectDay = ::showDay)
                    }
                }
            }
        }
    }

    if (adding.isNotEmpty()) {
        CalendarEventDialog(
            target = adding,
            gateway = gateway,
            onDismiss = { adding = "" },
            onCreated = {
                events = events + it
                adding = ""
            },
        )
    }
}

/** 現在の日時。画面を表示している間は毎分更新し、アプリに戻ったときもすぐ合わせる。 */
@Composable
private fun rememberCurrentMinute(): LocalDateTime {
    var now by remember { mutableStateOf(LocalDateTime.now()) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                now = LocalDateTime.now()
                delay(60_000 - System.currentTimeMillis() % 60_000)
            }
        }
    }
    return now
}

/** 表示切り替えのドロップダウン（日・週・月）。 */
@Composable
private fun ViewMenu(view: CalendarView, onChange: (CalendarView) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        OutlinedButton(onClick = { open = true }) {
            Text(view.label)
            Icon(Icons.Outlined.ArrowDropDown, contentDescription = "表示の切り替え")
        }
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            listOf(CalendarView.Day, CalendarView.Week, CalendarView.Month).forEach { option ->
                DropdownMenuItem(
                    text = { Text(option.label, color = if (option == view) MaterialTheme.colorScheme.primary else AgentColors.TextHigh) },
                    onClick = {
                        onChange(option)
                        open = false
                    },
                )
            }
        }
    }
}
