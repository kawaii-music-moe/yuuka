package moe.kawaiimusic.agentdesk.ui.screens

import android.content.Context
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.CalendarEvent
import moe.kawaiimusic.agentdesk.data.NewCalendarEvent
import moe.kawaiimusic.agentdesk.ui.components.AlertModal
import moe.kawaiimusic.agentdesk.ui.components.DateTimeField
import moe.kawaiimusic.agentdesk.ui.components.ErrorText
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.AgendaDay
import moe.kawaiimusic.agentdesk.util.CalendarView
import moe.kawaiimusic.agentdesk.util.agendaDays
import moe.kawaiimusic.agentdesk.util.calendarEventErrors
import moe.kawaiimusic.agentdesk.util.calendarLabel
import moe.kawaiimusic.agentdesk.util.containsToday
import moe.kawaiimusic.agentdesk.util.defaultEventStart
import moe.kawaiimusic.agentdesk.util.eventTimeLabel
import moe.kawaiimusic.agentdesk.util.eventsOn
import moe.kawaiimusic.agentdesk.util.layoutDayEvents
import moe.kawaiimusic.agentdesk.util.monthGridDays
import moe.kawaiimusic.agentdesk.util.oneHourAfter
import moe.kawaiimusic.agentdesk.util.periodLabel
import moe.kawaiimusic.agentdesk.util.shiftAnchor
import moe.kawaiimusic.agentdesk.util.startOfMonth
import moe.kawaiimusic.agentdesk.util.time
import moe.kawaiimusic.agentdesk.util.visibleDays
import moe.kawaiimusic.agentdesk.util.weekdayLabel
import java.time.LocalDate

private val WEEKDAYS = listOf("日", "月", "火", "水", "木", "金", "土")
private val HOUR_HEIGHT = 48.dp
private val HOUR_LABEL_WIDTH = 44.dp

/** 月・週の格子を出す画面幅（PWA の 640px）。狭い画面は日ごとの一覧（アジェンダ）にする。 */
private val WIDE_LAYOUT = 640.dp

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
fun CalendarScreen(gateway: AgentGateway) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("calendar", Context.MODE_PRIVATE) }
    val today = remember { LocalDate.now() }
    var viewKey by rememberSaveable { mutableStateOf(CalendarView.fromKey(prefs.getString("view", null)).key) }
    val view = CalendarView.fromKey(viewKey)
    // 表示の基準日。月表示はこの日を含む月、週表示はこの日を含む週（日曜始まり）、日表示はこの日。
    var anchor by rememberSaveable { mutableStateOf(today) }
    var events by remember { mutableStateOf<List<CalendarEvent>>(emptyList()) }
    var loading by remember { mutableStateOf(true) }
    var error by remember { mutableStateOf("") }
    // 予定追加フォームを開く日時（空なら閉じている）。日付だけなら 9 時、日時ならその時刻から。
    var adding by remember { mutableStateOf("") }
    val days = remember(view, anchor) { visibleDays(view, anchor) }
    val isCurrentPeriod = containsToday(view, anchor, today)

    // 素早く期間を移動したときは、最新の読み込みだけが反映される（前の読み込みは取り消す）。
    LaunchedEffect(view, anchor) {
        loading = true
        error = ""
        try {
            events = gateway.listCalendarEvents(days.first().toString(), days.last().toString())
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            error = "カレンダーを取得できません。"
        } finally {
            loading = false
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
        PageState(loading, error)
        if (!loading && error.isEmpty()) {
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val wide = maxWidth >= WIDE_LAYOUT
                when {
                    view == CalendarView.Month && wide ->
                        MonthGrid(anchor, events, today, onAdd = { openAdd(it.toString()) }, onSelectDay = ::showDay)
                    view == CalendarView.Day || wide ->
                        TimeGrid(days, events, today, showHeader = view == CalendarView.Week, onAdd = { openAdd(it) }, onSelectDay = ::showDay)
                    else -> {
                        val agenda = remember(view, anchor, events) { agendaDays(view, anchor, events) }
                        Agenda(agenda, today, onAdd = { openAdd(it.toString()) }, onSelectDay = ::showDay)
                    }
                }
            }
        }
    }

    if (adding.isNotEmpty()) {
        EventDialog(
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

/** 月表示のマス目（広い画面用）。マスのタップでその日の予定追加、日付の数字のタップでその日の日表示。 */
@Composable
private fun MonthGrid(anchor: LocalDate, events: List<CalendarEvent>, today: LocalDate, onAdd: (LocalDate) -> Unit, onSelectDay: (LocalDate) -> Unit) {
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
    val primary = MaterialTheme.colorScheme.primary
    Row(Modifier.padding(top = 4.dp).fillMaxWidth().height(IntrinsicSize.Min).background(AgentColors.Surface2)) {
        Box(Modifier.width(3.dp).fillMaxHeight().background(parseCssColor(event.color, primary)))
        Text(label, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(horizontal = 3.dp, vertical = 2.dp))
    }
}

/**
 * 週・日表示の時間軸グリッド。列＝日、縦＝0〜24 時。空き枠をタップすると、その日時で予定追加を依頼する。
 * 日表示では日付が上の見出しと重なるので、見出し行を出さない（`showHeader`）。
 */
@Composable
private fun TimeGrid(
    days: List<LocalDate>,
    events: List<CalendarEvent>,
    today: LocalDate,
    showHeader: Boolean,
    onAdd: (String) -> Unit,
    onSelectDay: (LocalDate) -> Unit,
) {
    val primary = MaterialTheme.colorScheme.primary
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
            Column(Modifier.width(HOUR_LABEL_WIDTH)) {
                repeat(24) { hour ->
                    Text(if (hour == 0) "" else "$hour:00", fontSize = 10.sp, color = AgentColors.TextMedium, modifier = Modifier.height(HOUR_HEIGHT).padding(start = 4.dp))
                }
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
                            Box(Modifier.width(3.dp).fillMaxHeight().background(parseCssColor(placed.event.color, primary)))
                            Column(Modifier.padding(horizontal = 3.dp, vertical = 2.dp)) {
                                Text(placed.event.title, fontSize = 11.sp, fontWeight = FontWeight.Bold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                Text("${time(placed.event.startsAt)}〜${time(placed.event.endsAt)}", fontSize = 10.sp, color = AgentColors.TextMedium, maxLines = 1)
                            }
                        }
                    }
                }
            }
        }
    }
}

/** スマホ向けの日ごとの予定一覧（月・週表示）。予定の無い日（週表示）からはその日の予定追加を依頼できる。 */
@Composable
private fun Agenda(days: List<AgendaDay>, today: LocalDate, onAdd: (LocalDate) -> Unit, onSelectDay: (LocalDate) -> Unit) {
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
                            isToday -> primary
                            past -> AgentColors.TextMedium
                            else -> AgentColors.TextHigh
                        },
                    )
                    Text(weekdayLabel(group.day), fontSize = 11.sp, color = AgentColors.TextMedium)
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    group.events.forEach { event ->
                        Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min).background(AgentColors.Surface1)) {
                            Box(Modifier.width(3.dp).fillMaxHeight().background(parseCssColor(event.color, primary)))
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
            moe.kawaiimusic.agentdesk.ui.components.Divider()
        }
    }
}

/** 予定の追加フォーム。`target` が `YYYY-MM-DD` ならその日の 09:00〜10:00、日時ならその時刻から 1 時間を初期値にする。 */
@Composable
private fun EventDialog(target: String, gateway: AgentGateway, onDismiss: () -> Unit, onCreated: (CalendarEvent) -> Unit) {
    val initialStart = remember(target) { defaultEventStart(target) }
    var title by remember(target) { mutableStateOf("") }
    var startsAt by remember(target) { mutableStateOf(initialStart) }
    var endsAt by remember(target) { mutableStateOf(oneHourAfter(initialStart)) }
    var description by remember(target) { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    var saveError by remember { mutableStateOf("") }
    var validationError by remember { mutableStateOf("") }
    val scope = rememberCoroutineScope()

    fun save() {
        val missing = calendarEventErrors(title, startsAt, endsAt)
        if (missing.isNotEmpty()) {
            validationError = missing.joinToString("\n")
            return
        }
        saving = true
        saveError = ""
        scope.launch {
            try {
                onCreated(
                    gateway.createCalendarEvent(
                        NewCalendarEvent(
                            title = title.trim(),
                            startsAt = startsAt,
                            endsAt = endsAt.ifEmpty { null },
                            description = description.trim().ifEmpty { null },
                        ),
                    ),
                )
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                saveError = if (e is ApiException && e.status == 400) "入力内容を確認してください。" else "予定を追加できませんでした。もう一度お試しください。"
            } finally {
                saving = false
            }
        }
    }

    Dialog(onDismissRequest = onDismiss) {
        Column(
            Modifier
                .fillMaxWidth()
                .background(AgentColors.Surface1, RoundedCornerShape(8.dp))
                .verticalScroll(rememberScrollState())
                .padding(20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text("予定を追加", fontSize = 18.sp, fontWeight = FontWeight.Bold)
            OutlinedTextField(title, { title = it }, label = { Text("タイトル") }, placeholder = { Text("例: 打ち合わせ") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            DateTimeField("開始", startsAt, { value ->
                startsAt = value
                // 開始を動かしたら、終了が開始より前にならないよう 1 時間後へ寄せる。
                if (endsAt.isEmpty() || endsAt <= value) endsAt = oneHourAfter(value)
            }, Modifier.fillMaxWidth())
            DateTimeField("終了", endsAt, { endsAt = it }, Modifier.fillMaxWidth())
            OutlinedTextField(description, { description = it }, label = { Text("メモ（任意）") }, modifier = Modifier.fillMaxWidth().heightIn(min = 96.dp))
            ErrorText(saveError)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.End)) {
                OutlinedButton(onClick = onDismiss) { Text("キャンセル") }
                Button(onClick = ::save, enabled = !saving) { Text(if (saving) "追加中…" else "追加") }
            }
        }
    }
    AlertModal(validationError, onDismiss = { validationError = "" })
}
