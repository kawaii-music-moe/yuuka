package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.CancellationException
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.CalendarEvent
import moe.kawaiimusic.agentdesk.ui.Screen
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.PageTitle
import moe.kawaiimusic.agentdesk.ui.components.SectionTitle
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.fullDate
import moe.kawaiimusic.agentdesk.util.localDateKey
import moe.kawaiimusic.agentdesk.util.monthLabel
import moe.kawaiimusic.agentdesk.util.parseDateTime
import moe.kawaiimusic.agentdesk.util.time
import java.time.LocalDate
import java.time.YearMonth

private val WEEKDAYS = listOf("日", "月", "火", "水", "木", "金", "土")

/** 月表示の 6 週 × 7 日（日曜始まり・PWA と同じ 42 マス）。 */
internal fun calendarDays(month: YearMonth): List<LocalDate> {
    val first = month.atDay(1)
    val offset = first.dayOfWeek.value % 7 // 日曜 = 0
    val start = first.minusDays(offset.toLong())
    return List(42) { start.plusDays(it.toLong()) }
}

/** `#rrggbb` → Color（解釈できなければ primary）。 */
internal fun parseCssColor(value: String, fallback: Color): Color = runCatching {
    val hex = value.removePrefix("#")
    val rgb = when (hex.length) {
        3 -> hex.map { "$it$it" }.joinToString("")
        6 -> hex
        else -> error("unsupported")
    }
    Color(0xFF000000 or rgb.toLong(16))
}.getOrDefault(fallback)

@Composable
fun CalendarScreen(gateway: AgentGateway, navigate: (Screen) -> Unit) {
    val today = remember { LocalDate.now() }
    var cursor by rememberSaveable { mutableStateOf(YearMonth.from(today)) }
    var events by remember { mutableStateOf<List<CalendarEvent>>(emptyList()) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf("") }
    val days = remember(cursor) { calendarDays(cursor) }

    LaunchedEffect(cursor) {
        loading = true
        try {
            events = gateway.listCalendarEvents(localDateKey(days.first()), localDateKey(days.last()))
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = "カレンダーを取得できません。"
        } finally {
            loading = false
        }
    }

    // ローカル日付で比較する（UTC 基準だと JST の予定が翌日の枠にずれる・PWA issue #43）。
    fun itemsOf(day: LocalDate) = events.filter { parseDateTime(it.startsAt).toLocalDate() == day }

    ScreenColumn {
        PageTitle("カレンダー", "Google カレンダーとエージェントの予定") {
            OutlinedButton(onClick = { navigate(Screen.Settings) }) { Text("連携設定") }
        }
        Row(
            Modifier.fillMaxWidth().padding(bottom = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(20.dp, Alignment.CenterHorizontally),
        ) {
            OutlinedButton(onClick = { cursor = cursor.minusMonths(1) }) { Text("前月") }
            Text(monthLabel(cursor), fontWeight = FontWeight.Bold)
            OutlinedButton(onClick = { cursor = cursor.plusMonths(1) }) { Text("次月") }
        }
        PageState(loading, error)
        if (loading) return@ScreenColumn
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            // PWA と同じく、狭い画面（< 640px）では月グリッドの代わりに予定一覧（アジェンダ）を出す。
            if (maxWidth >= 640.dp) {
                MonthGrid(cursor, days, today, ::itemsOf)
            } else {
                Agenda(events)
            }
        }
    }
}

@Composable
private fun MonthGrid(cursor: YearMonth, days: List<LocalDate>, today: LocalDate, itemsOf: (LocalDate) -> List<CalendarEvent>) {
    val primary = MaterialTheme.colorScheme.primary
    Column(Modifier.border(1.dp, AgentColors.Line)) {
        Row {
            WEEKDAYS.forEach {
                Text(
                    it,
                    fontSize = 12.sp,
                    color = AgentColors.TextMedium,
                    modifier = Modifier.weight(1f).border(0.5.dp, AgentColors.Line).padding(8.dp),
                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                )
            }
        }
        days.chunked(7).forEach { week ->
            Row {
                week.forEach { day ->
                    val outside = day.monthValue != cursor.monthValue
                    Column(
                        Modifier
                            .weight(1f)
                            .height(110.dp)
                            .border(0.5.dp, AgentColors.Line)
                            .background(if (outside) AgentColors.Surface1 else Color.Transparent)
                            .padding(5.dp),
                    ) {
                        val isToday = day == today
                        Text(
                            "${day.dayOfMonth}",
                            fontSize = 12.sp,
                            color = when {
                                isToday -> Color.Black
                                outside -> AgentColors.TextMedium
                                else -> AgentColors.TextHigh
                            },
                            modifier = if (isToday) Modifier.background(primary, RoundedCornerShape(2.dp)).padding(horizontal = 5.dp, vertical = 1.dp) else Modifier,
                        )
                        itemsOf(day).forEach { event ->
                            Row(
                                Modifier.padding(top = 4.dp).fillMaxWidth().height(IntrinsicSize.Min).background(AgentColors.Surface2),
                            ) {
                                Box(Modifier.width(3.dp).fillMaxHeight().background(parseCssColor(event.color, primary)))
                                Text(
                                    "${time(event.startsAt)} ${event.title}",
                                    fontSize = 11.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.padding(horizontal = 3.dp, vertical = 2.dp),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun Agenda(events: List<CalendarEvent>) {
    val primary = MaterialTheme.colorScheme.primary
    Column {
        SectionTitle("今後の予定")
        Divider()
        events.forEach { event ->
            Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min).padding(vertical = 13.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Box(Modifier.width(3.dp).fillMaxHeight().background(parseCssColor(event.color, primary)))
                Column {
                    Text(event.title, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                    Text(
                        "${fullDate(event.startsAt)} ${time(event.startsAt)} · ${event.calendar}",
                        fontSize = 12.sp,
                        color = AgentColors.TextMedium,
                        modifier = Modifier.padding(top = 4.dp),
                    )
                }
            }
            Divider()
        }
    }
}
