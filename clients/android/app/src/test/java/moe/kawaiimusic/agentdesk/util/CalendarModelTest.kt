package moe.kawaiimusic.agentdesk.util

import moe.kawaiimusic.agentdesk.data.CalendarEvent
import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.LocalDate
import java.time.ZoneId

// clients/pwa/src/utils/calendar.test.ts と同じ考え方の確認。
class CalendarModelTest {
    private val tokyo = ZoneId.of("Asia/Tokyo")

    private fun event(id: String, start: String, end: String, calendar: String = "primary", name: String? = null) =
        CalendarEvent(id, id, "2026-10-06T$start:00+09:00", "2026-10-06T$end:00+09:00", calendar, name, "#bb86fc")

    @Test
    fun periodLabelsMatchThePwa() {
        val day = LocalDate.of(2026, 10, 6)
        assertEquals("2026年10月", periodLabel(CalendarView.Month, day))
        assertEquals("2026年10月6日(火)", periodLabel(CalendarView.Day, day))
        assertEquals("2026年10月4日〜10日", periodLabel(CalendarView.Week, day))
        assertEquals("2026年9月27日〜10月3日", periodLabel(CalendarView.Week, LocalDate.of(2026, 9, 30)))
        assertEquals("2026年12月27日〜2027年1月2日", periodLabel(CalendarView.Week, LocalDate.of(2026, 12, 30)))
    }

    @Test
    fun shiftAnchorMovesByThePeriod() {
        val day = LocalDate.of(2026, 10, 6)
        assertEquals(LocalDate.of(2026, 11, 1), shiftAnchor(CalendarView.Month, day, 1))
        assertEquals(LocalDate.of(2026, 9, 29), shiftAnchor(CalendarView.Week, day, -1))
        assertEquals(LocalDate.of(2026, 10, 7), shiftAnchor(CalendarView.Day, day, 1))
    }

    @Test
    fun overlappingEventsShareTheColumnWidth() {
        val events = listOf(event("a", "09:00", "10:00"), event("b", "09:30", "11:00"), event("c", "12:00", "12:10"))
        val placed = layoutDayEvents(events, LocalDate.of(2026, 10, 6), tokyo).associateBy { it.event.id }
        assertEquals(0 to 2, placed.getValue("a").lane to placed.getValue("a").lanes)
        assertEquals(1 to 2, placed.getValue("b").lane to placed.getValue("b").lanes)
        assertEquals(0 to 1, placed.getValue("c").lane to placed.getValue("c").lanes)
        // 短い予定も最小の長さで描く。
        assertEquals(12 * 60 + MIN_EVENT_MINUTES, placed.getValue("c").end)
    }

    @Test
    fun eventsSpanningMidnightContinueOnTheNextDay() {
        fun span(id: String, start: String, end: String) =
            CalendarEvent(id, id, "${start}:00+09:00", "${end}:00+09:00", "primary", null, "#bb86fc")
        val events = listOf(
            span("overnight", "2026-10-06T23:00", "2026-10-07T02:00"),
            span("ends-at-midnight", "2026-10-06T22:00", "2026-10-07T00:00"),
            span("morning", "2026-10-07T09:00", "2026-10-07T10:00"),
        )
        val day = LocalDate.of(2026, 10, 6)
        val next = LocalDate.of(2026, 10, 7)

        assertEquals(listOf("overnight", "morning"), eventsOn(events, next, tokyo).map { it.id })
        val placed = layoutDayEvents(events, next, tokyo).associateBy { it.event.id }
        assertEquals(0 to 120, placed.getValue("overnight").start to placed.getValue("overnight").end)
        assertEquals(null, placed["ends-at-midnight"])

        assertEquals("〜02:00", eventTimeLabel(events[0], next, tokyo))
        assertEquals("23:00", eventTimeLabel(events[0], day, tokyo))

        assertEquals(
            listOf(day to listOf("ends-at-midnight", "overnight"), next to listOf("overnight", "morning")),
            agendaDays(CalendarView.Month, day, events, day, tokyo).map { it.day to it.events.map { e -> e.id } },
        )
    }

    @Test
    fun monthAgendaAlwaysShowsToday() {
        val today = LocalDate.of(2026, 10, 20)
        assertEquals(listOf(AgendaDay(today, emptyList())), agendaDays(CalendarView.Month, LocalDate.of(2026, 10, 6), emptyList(), today, tokyo))
        // 別の月を見ているときは出さない。
        assertEquals(emptyList<AgendaDay>(), agendaDays(CalendarView.Month, LocalDate.of(2026, 11, 1), emptyList(), today, tokyo))
    }

    @Test
    fun calendarLabelHidesRawGoogleIds() {
        assertEquals("", calendarLabel(event("a", "09:00", "10:00", calendar = "abc@group.calendar.google.com")))
        assertEquals("仕事", calendarLabel(event("a", "09:00", "10:00", calendar = "abc@group.calendar.google.com", name = "仕事")))
        assertEquals("primary", calendarLabel(event("a", "09:00", "10:00")))
    }

    @Test
    fun eventFormHelpers() {
        assertEquals("2026-10-06T09:00", defaultEventStart("2026-10-06"))
        assertEquals("2026-10-06T14:00", defaultEventStart("2026-10-06T14:00"))
        assertEquals("2026-10-07T00:30", oneHourAfter("2026-10-06T23:30"))
        assertEquals(listOf("タイトルを入力してください。", "終了日時は開始日時より後にしてください。"), calendarEventErrors(" ", "2026-10-06T10:00", "2026-10-06T09:00"))
    }
}
