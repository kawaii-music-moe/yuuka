package moe.kawaiimusic.agentdesk.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.coerceIn
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import moe.kawaiimusic.agentdesk.data.CalendarEvent
import moe.kawaiimusic.agentdesk.ui.components.Divider
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.AgendaDay
import moe.kawaiimusic.agentdesk.util.calendarLabel
import moe.kawaiimusic.agentdesk.util.eventTimeLabel
import moe.kawaiimusic.agentdesk.util.eventsOn
import moe.kawaiimusic.agentdesk.util.layoutDayEvents
import moe.kawaiimusic.agentdesk.util.monthGridDays
import moe.kawaiimusic.agentdesk.util.time
import moe.kawaiimusic.agentdesk.util.weekdayLabel
import java.time.LocalDate
import java.time.LocalDateTime

private val WEEKDAYS = listOf("日", "月", "火", "水", "木", "金", "土")
private val HOUR_HEIGHT = 48.dp
private val HOUR_LABEL_WIDTH = 44.dp
private val NOW_LABEL_HEIGHT = 18.dp

/** `#rrggbb` → Color（解釈できなければ primary）。 */
private fun parseCssColor(value: String, fallback: Color): Color = runCatching {
    val hex = value.removePrefix("#")
    val rgb = when (hex.length) {
        3 -> hex.map { "$it$it" }.joinToString("")
        6 -> hex
        else -> error("unsupported")
    }
    Color(0xFF000000 or rgb.toLong(16))
}.getOrDefault(fallback)

/** 予定の左端に付ける、カレンダーの色の帯。 */
@Composable
private fun EventColorBar(event: CalendarEvent) {
    Box(Modifier.width(3.dp).fillMaxHeight().background(parseCssColor(event.color, MaterialTheme.colorScheme.primary)))
}

/** 月表示のマス目（広い画面用）。マスのタップでその日の予定追加、日付の数字のタップでその日の日表示。 */
@Composable
internal fun MonthGrid(anchor: LocalDate, events: List<CalendarEvent>, today: LocalDate, onAdd: (LocalDate) -> Unit, onSelectDay: (LocalDate) -> Unit) {
    val primary = MaterialTheme.colorScheme.primary
    // 42 マスの日付と、各マスに出す予定とその表示文。予定の日時の解析は重いので、再コンポーズのたびにやり直さない。
    val weeks = remember(anchor, events) {
        monthGridDays(anchor)
            .map { day -> day to eventsOn(events, day).map { event -> event to "${eventTimeLabel(event, day)} ${event.title}" } }
            .chunked(7)
    }
    Column(Modifier.border(1.dp, AgentColors.Line)) {
        Row {
            WEEKDAYS.forEach {
                Text(it, fontSize = 12.sp, color = AgentColors.TextMedium, textAlign = TextAlign.Center, modifier = Modifier.weight(1f).border(0.5.dp, AgentColors.Line).padding(8.dp))
            }
        }
        weeks.forEach { week ->
            Row {
                week.forEach { (day, dayEvents) ->
                    val outside = day.monthValue != anchor.monthValue
                    val isToday = day == today
                    Column(
                        Modifier
                            .weight(1f)
                            .height(110.dp)
                            .border(0.5.dp, AgentColors.Line)
                            .background(if (outside) AgentColors.Surface1 else Color.Transparent)
                            .clickable { onAdd(day) }
                            .padding(5.dp),
                    ) {
                        Text(
                            "${day.dayOfMonth}",
                            fontSize = 12.sp,
                            color = when {
                                isToday -> Color.Black
                                outside -> AgentColors.TextMedium
                                else -> AgentColors.TextHigh
                            },
                            modifier = Modifier
                                .then(if (isToday) Modifier.background(primary, RoundedCornerShape(2.dp)) else Modifier)
                                .clickable { onSelectDay(day) }
                                .padding(horizontal = 5.dp, vertical = 1.dp),
                        )
                        dayEvents.forEach { (event, label) -> EventChip(event, label) }
                    }
                }
            }
        }
    }
}

@Composable
private fun EventChip(event: CalendarEvent, label: String) {
    Row(Modifier.padding(top = 4.dp).fillMaxWidth().height(IntrinsicSize.Min).background(AgentColors.Surface2)) {
        EventColorBar(event)
        Text(label, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 3.dp, vertical = 2.dp))
    }
}

/**
 * 週・日表示の時間軸グリッド。列＝日、縦＝0〜24 時。空き枠をタップすると、その日時で予定追加を依頼する。
 * 日表示では日付が上の見出しと重なるので、見出し行を出さない（`showHeader`）。
 * 今日の列には現在時刻の線を引き、左の時刻の欄にその時刻を出す。
 */
@Composable
internal fun TimeGrid(
    days: List<LocalDate>,
    events: List<CalendarEvent>,
    now: LocalDateTime,
    showHeader: Boolean,
    onAdd: (String) -> Unit,
    onSelectDay: (LocalDate) -> Unit,
) {
    val primary = MaterialTheme.colorScheme.primary
    val today = now.toLocalDate()
    val nowOffset = HOUR_HEIGHT * ((now.hour * 60 + now.minute) / 60f)
    val hourPx = with(LocalDensity.current) { HOUR_HEIGHT.toPx() }
    // 日ごとの予定の配置（日時の解析を含む）は、日付か予定が変わったときだけ計算し直す。
    val layouts = remember(days, events) { days.map { layoutDayEvents(events, it) } }
    Column(Modifier.fillMaxWidth().border(1.dp, AgentColors.Line)) {
        if (showHeader) {
            Row {
                Spacer(Modifier.width(HOUR_LABEL_WIDTH))
                days.forEach { day ->
                    Column(
                        Modifier.weight(1f).clickable(enabled = days.size > 1) { onSelectDay(day) }.padding(vertical = 6.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        Text(weekdayLabel(day), fontSize = 11.sp, color = AgentColors.TextMedium)
                        Text(
                            "${day.dayOfMonth}",
                            fontSize = 15.sp,
                            fontWeight = FontWeight.Bold,
                            color = if (day == today) Color.Black else AgentColors.TextHigh,
                            modifier = if (day == today) Modifier.background(primary, RoundedCornerShape(12.dp)).padding(horizontal = 7.dp) else Modifier,
                        )
                    }
                }
            }
        }
        Row(Modifier.height(HOUR_HEIGHT * 24)) {
            Box(Modifier.width(HOUR_LABEL_WIDTH)) {
                Column {
                    repeat(24) { hour ->
                        Text(if (hour == 0) "" else "$hour:00", fontSize = 10.sp, color = AgentColors.TextMedium, modifier = Modifier.height(HOUR_HEIGHT).padding(start = 4.dp))
                    }
                }
                if (today in days) NowLabel(now, nowOffset)
            }
            days.forEachIndexed { index, day ->
                BoxWithConstraints(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .border(0.5.dp, AgentColors.Line)
                        .pointerInput(day) {
                            detectTapGestures { offset ->
                                val hour = (offset.y / hourPx).toInt().coerceIn(0, 23)
                                onAdd("${day}T%02d:00".format(hour))
                            }
                        },
                ) {
                    Column(Modifier.fillMaxSize()) {
                        repeat(24) { Box(Modifier.fillMaxWidth().height(HOUR_HEIGHT).border(0.25.dp, AgentColors.Line)) }
                    }
                    val columnWidth = maxWidth
                    layouts[index].forEach { placed ->
                        val laneWidth = columnWidth / placed.lanes
                        Row(
                            Modifier
                                .offset(x = laneWidth * placed.lane, y = HOUR_HEIGHT * (placed.start / 60f))
                                .width(laneWidth - 2.dp)
                                .height(HOUR_HEIGHT * ((placed.end - placed.start) / 60f))
                                .background(AgentColors.Surface2, RoundedCornerShape(2.dp))
                                .clickable { },
                        ) {
                            EventColorBar(placed.event)
                            Column(Modifier.padding(horizontal = 3.dp, vertical = 2.dp)) {
                                Text(placed.event.title, fontSize = 11.sp, fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                Text("${time(placed.event.startsAt)}〜${time(placed.event.endsAt)}", fontSize = 10.sp, color = AgentColors.TextMedium, maxLines = 1)
                            }
                        }
                    }
                    if (day == today) NowLine(nowOffset)
                }
            }
        }
    }
}

/** 現在時刻の札（時刻の欄）。線の高さに中心を合わせ、0 時と 24 時の近くでは枠からはみ出さないようにする。 */
@Composable
private fun NowLabel(now: LocalDateTime, y: Dp) {
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier
            .offset(y = (y - NOW_LABEL_HEIGHT / 2).coerceIn(0.dp, HOUR_HEIGHT * 24 - NOW_LABEL_HEIGHT))
            .fillMaxWidth()
            .height(NOW_LABEL_HEIGHT)
            .background(AgentColors.Error, RoundedCornerShape(4.dp))
            .semantics(mergeDescendants = true) { contentDescription = "現在時刻" },
    ) {
        Text("%d:%02d".format(now.hour, now.minute), fontSize = 11.sp, lineHeight = 11.sp, fontWeight = FontWeight.Bold, color = Color.Black, maxLines = 1)
    }
}

/** 今日の列に引く現在時刻の線。予定の上に重ねる（タップは下の予定や空き枠に通す）。 */
@Composable
private fun NowLine(y: Dp) {
    Box(Modifier.offset(y = y - 1.dp).fillMaxWidth().height(2.dp).background(AgentColors.Error))
}

/** スマホ向けの日ごとの予定一覧（月・週表示）。予定の無い日（週表示）からはその日の予定追加を依頼できる。 */
@Composable
internal fun Agenda(days: List<AgendaDay>, today: LocalDate, onAdd: (LocalDate) -> Unit, onSelectDay: (LocalDate) -> Unit) {
    val primary = MaterialTheme.colorScheme.primary
    if (days.isEmpty()) {
        Text("予定はありません", fontSize = 14.sp, color = AgentColors.TextMedium, modifier = Modifier.padding(vertical = 20.dp))
        return
    }
    Column(Modifier.fillMaxWidth()) {
        days.forEach { group ->
            val isToday = group.day == today
            val past = group.day.isBefore(today)
            Row(Modifier.fillMaxWidth().padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Column(
                    Modifier.width(44.dp).clickable { onSelectDay(group.day) },
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        "${group.day.dayOfMonth}",
                        fontSize = 20.sp,
                        fontWeight = FontWeight.Bold,
                        color = when {
                            isToday -> Color.Black
                            past -> AgentColors.TextMedium
                            else -> AgentColors.TextHigh
                        },
                        modifier = if (isToday) Modifier.background(primary, RoundedCornerShape(14.dp)).padding(horizontal = 8.dp) else Modifier,
                    )
                    Text(
                        if (isToday) "今日(${weekdayLabel(group.day)})" else weekdayLabel(group.day),
                        fontSize = 11.sp,
                        color = if (isToday) primary else AgentColors.TextMedium,
                        textAlign = TextAlign.Center,
                    )
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    group.events.forEach { event ->
                        Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min).background(AgentColors.Surface1)) {
                            EventColorBar(event)
                            Row(Modifier.padding(8.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                Text(eventTimeLabel(event, group.day), fontSize = 12.sp, color = AgentColors.TextMedium)
                                Column {
                                    Text(event.title, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                                    val label = calendarLabel(event)
                                    if (label.isNotEmpty()) Text(label, fontSize = 11.sp, color = AgentColors.TextMedium)
                                }
                            }
                        }
                    }
                    if (group.events.isEmpty()) {
                        TextButton(onClick = { onAdd(group.day) }) { Text("予定なし（追加する）", fontSize = 13.sp, color = AgentColors.TextMedium) }
                    }
                }
            }
            Divider()
        }
    }
}
