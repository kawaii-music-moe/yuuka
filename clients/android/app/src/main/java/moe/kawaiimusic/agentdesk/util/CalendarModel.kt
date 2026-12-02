package moe.kawaiimusic.agentdesk.util

import moe.kawaiimusic.agentdesk.data.CalendarEvent
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.TextStyle
import java.util.Locale

// カレンダー画面の日付計算（clients/pwa/src/utils/calendar.ts と同じ）。日付の比較はすべて端末のローカル日付で行う
// （UTC 基準で比較すると、JST の 09:00〜23:59 の予定が翌日の枠に表示されてしまう・issue #43）。

/** 表示の種類。 */
enum class CalendarView(val key: String, val label: String) {
    Day("day", "日"),
    Week("week", "週"),
    Month("month", "月"),
    ;

    companion object {
        fun fromKey(key: String?): CalendarView = entries.firstOrNull { it.key == key } ?: Month
    }
}

/** その日を含む週の日曜日。 */
fun startOfWeek(day: LocalDate): LocalDate = day.minusDays((day.dayOfWeek.value % 7).toLong())

fun startOfMonth(day: LocalDate): LocalDate = day.withDayOfMonth(1)

private fun range(start: LocalDate, length: Int) = List(length) { start.plusDays(it.toLong()) }

/** 月表示のマス（前後の月を含む 6 週 = 42 日）。 */
fun monthGridDays(anchor: LocalDate): List<LocalDate> = range(startOfWeek(startOfMonth(anchor)), 42)

/** 週表示の 7 日（日曜始まり）。 */
fun weekDays(anchor: LocalDate): List<LocalDate> = range(startOfWeek(anchor), 7)

/** 表示に並ぶ日（予定の取得範囲にも使う）。 */
fun visibleDays(view: CalendarView, anchor: LocalDate): List<LocalDate> = when (view) {
    CalendarView.Month -> monthGridDays(anchor)
    CalendarView.Week -> weekDays(anchor)
    CalendarView.Day -> listOf(anchor)
}

/** 前後の期間へ移動した基準日。月表示は月初、週・日表示は 7 日・1 日ずつ動かす。 */
fun shiftAnchor(view: CalendarView, anchor: LocalDate, amount: Int): LocalDate = when (view) {
    CalendarView.Month -> startOfMonth(anchor).plusMonths(amount.toLong())
    CalendarView.Week -> anchor.plusDays(7L * amount)
    CalendarView.Day -> anchor.plusDays(amount.toLong())
}

/** 表示中の期間が今日を含むか（月表示は前後の月のマスを除いて判定する）。 */
fun containsToday(view: CalendarView, anchor: LocalDate, today: LocalDate): Boolean =
    if (view == CalendarView.Month) {
        anchor.year == today.year && anchor.monthValue == today.monthValue
    } else {
        today in visibleDays(view, anchor)
    }

fun weekdayLabel(day: LocalDate): String = day.dayOfWeek.getDisplayName(TextStyle.SHORT, Locale.JAPAN)

private fun ymd(day: LocalDate) = "${day.year}年${day.monthValue}月${day.dayOfMonth}日"

/** 期間の見出し（例: 2026年10月 / 2026年10月4日〜10日 / 2026年10月6日(火)）。 */
fun periodLabel(view: CalendarView, anchor: LocalDate): String = when (view) {
    CalendarView.Month -> "${anchor.year}年${anchor.monthValue}月"
    CalendarView.Day -> "${ymd(anchor)}(${weekdayLabel(anchor)})"
    CalendarView.Week -> {
        val days = weekDays(anchor)
        val first = days.first()
        val last = days.last()
        val end = when {
            first.year != last.year -> ymd(last)
            first.monthValue != last.monthValue -> "${last.monthValue}月${last.dayOfMonth}日"
            else -> "${last.dayOfMonth}日"
        }
        "${ymd(first)}〜$end"
    }
}

/** 予定が前日以前から続いていて、その日の 0 時より前に始まっているか。 */
fun startsBefore(event: CalendarEvent, day: LocalDate, zone: ZoneId = ZoneId.systemDefault()): Boolean =
    parseDateTime(event.startsAt, zone).toLocalDate() < day

/**
 * その日に掛かる予定（開始時刻順）。その日に始まる予定に加え、前日以前に始まりその日の 0 時より後まで続く
 * （日付をまたぐ）予定も含める。終了がちょうど 0 時の予定は翌日に出さない。
 */
fun eventsOn(events: List<CalendarEvent>, day: LocalDate, zone: ZoneId = ZoneId.systemDefault()): List<CalendarEvent> {
    val dayStart = day.atStartOfDay(zone)
    return events
        .filter {
            val start = parseDateTime(it.startsAt, zone)
            when {
                start.toLocalDate() == day -> true
                start.toLocalDate() > day -> false
                else -> parseDateTime(it.endsAt, zone).isAfter(dayStart)
            }
        }
        .sortedBy { parseDateTime(it.startsAt, zone) }
}

/** その日の欄に出す時刻。前日から続く予定は終了時刻（`〜02:00`）、それ以外は開始時刻。 */
fun eventTimeLabel(event: CalendarEvent, day: LocalDate, zone: ZoneId = ZoneId.systemDefault()): String =
    if (startsBefore(event, day, zone)) "〜${time(event.endsAt, zone)}" else time(event.startsAt, zone)

data class AgendaDay(val day: LocalDate, val events: List<CalendarEvent>)

/**
 * スマホ向けの日ごとの一覧。週表示は予定の無い日も含めて 7 日分、月表示は基準日の月で予定のある日だけ。
 * 日表示は時間軸で見せるので使わない。
 */
fun agendaDays(view: CalendarView, anchor: LocalDate, events: List<CalendarEvent>, zone: ZoneId = ZoneId.systemDefault()): List<AgendaDay> {
    if (view == CalendarView.Week) return weekDays(anchor).map { AgendaDay(it, eventsOn(events, it, zone)) }
    return range(startOfMonth(anchor), anchor.lengthOfMonth())
        .map { AgendaDay(it, eventsOn(events, it, zone)) }
        .filter { it.events.isNotEmpty() }
}

/** 予定に表示するカレンダー名。人間可読の `calendarName` を優先し、生の Google カレンダー ID しか無ければ出さない。 */
fun calendarLabel(event: CalendarEvent): String =
    event.calendarName?.takeIf { it.isNotEmpty() } ?: if ('@' in event.calendar) "" else event.calendar

private const val DAY_MINUTES = 24 * 60

/** 短すぎる予定も読めるよう、描画上の最小の長さ（分）。 */
const val MIN_EVENT_MINUTES = 30

/** 時間軸上の予定の配置。`start`/`end` はその日の 0 時からの分、`lane`/`lanes` は重なりの横分割。 */
data class TimedEvent(val event: CalendarEvent, val start: Int, val end: Int, val lane: Int, val lanes: Int)

/**
 * 時間軸に並べる予定の配置を求める。重なり合う予定のまとまりごとに、同時に重なる最大数で横に等分する。
 * 翌日以降に終わる予定はその日の終わりまで、前日以前から続く予定はその日の 0 時から描く。
 */
fun layoutDayEvents(events: List<CalendarEvent>, day: LocalDate, zone: ZoneId = ZoneId.systemDefault()): List<TimedEvent> {
    data class Item(val event: CalendarEvent, val start: Int, val end: Int)

    val items = eventsOn(events, day, zone)
        .map { event ->
            val startAt = parseDateTime(event.startsAt, zone)
            val endAt = parseDateTime(event.endsAt, zone)
            val start = if (startAt.toLocalDate() < day) 0 else startAt.hour * 60 + startAt.minute
            val end = if (endAt.toLocalDate() == day) endAt.hour * 60 + endAt.minute else DAY_MINUTES
            Item(event, start, minOf(DAY_MINUTES, maxOf(end, start + MIN_EVENT_MINUTES)))
        }
        .sortedWith(compareBy<Item> { it.start }.thenByDescending { it.end })

    val placed = mutableListOf<TimedEvent>()
    val cluster = mutableListOf<Pair<Item, Int>>()
    val laneEnds = mutableListOf<Int>()
    var clusterEnd = -1
    fun flush() {
        val lanes = maxOf(1, laneEnds.size)
        cluster.forEach { (item, lane) -> placed += TimedEvent(item.event, item.start, item.end, lane, lanes) }
        cluster.clear()
        laneEnds.clear()
        clusterEnd = -1
    }
    for (item in items) {
        if (item.start >= clusterEnd) flush()
        var lane = laneEnds.indexOfFirst { it <= item.start }
        if (lane == -1) {
            lane = laneEnds.size
            laneEnds += item.end
        } else {
            laneEnds[lane] = item.end
        }
        cluster += item to lane
        clusterEnd = maxOf(clusterEnd, item.end)
    }
    flush()
    return placed
}

/** 予定追加フォームの既定の開始日時。`YYYY-MM-DD` ならその日の 09:00、日時ならそのまま。 */
fun defaultEventStart(target: String): String = if ('T' in target) target else "${target}T09:00"

/** 開始の 1 時間後（`YYYY-MM-DDTHH:MM`）。解釈できなければ空。 */
fun oneHourAfter(startsAt: String): String = runCatching {
    java.time.LocalDateTime.parse(startsAt).plusHours(1).toString().take(16)
}.getOrDefault("")

/** 予定追加の入力不足の案内（無ければ空）。 */
fun calendarEventErrors(title: String, startsAt: String, endsAt: String): List<String> = listOfNotNull(
    "タイトルを入力してください。".takeIf { title.isBlank() },
    "開始日時を入力してください。".takeIf { startsAt.isEmpty() },
    "終了日時は開始日時より後にしてください。".takeIf { startsAt.isNotEmpty() && endsAt.isNotEmpty() && endsAt < startsAt },
)
