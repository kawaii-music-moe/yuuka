package moe.kawaiimusic.agentdesk.util

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import java.time.LocalDate
import java.time.ZoneId
import java.time.YearMonth
import java.time.ZonedDateTime
import java.time.format.DateTimeParseException

class FormatTest {
    private val tokyo = ZoneId.of("Asia/Tokyo")

    @Test
    fun yenFormatsWithoutDecimals() {
        assertEquals("￥1,234", yen(1234))
    }

    @Test
    fun timesUseLocalZone() {
        // UTC 15:00 は JST の翌日 0:00（PWA issue #43 と同じ境界）。
        assertEquals("00:00", time("2026-09-23T15:00:00.000Z", tokyo))
        assertEquals("9/24(木)", shortDate("2026-09-23T15:00:00Z", tokyo))
        assertEquals("2026/9/24", fullDate("2026-09-24T10:00:00+09:00", tokyo))
    }

    @Test
    fun dayLabelsUseJapaneseWeekdays() {
        // 2026-09-21 は月曜。曜日の並びがずれていないことを 1 週間分で確かめる。
        val week = (21..27).map { LocalDate.of(2026, 9, it) }
        assertEquals(listOf("月", "火", "水", "木", "金", "土", "日"), week.map(::weekdayLabel))
        assertEquals("9/27(日)", monthDayLabel(week.last()))
        assertEquals("2026年9月21日", yearMonthDayLabel(week.first()))
    }

    private fun tokyoAt(day: Int, hour: Int, minute: Int = 0) = ZonedDateTime.of(2026, 9, day, hour, minute, 0, 0, tokyo)

    @Test
    fun parseDateOnlyAsUtcMidnight() {
        // `new Date('2026-09-24')` と同じく UTC 0 時（JST 9 時）。
        assertEquals(tokyoAt(24, 9), parseDateTime("2026-09-24", tokyo))
    }

    @Test
    fun parseDateTimeWithOffset() {
        assertEquals(tokyoAt(24, 10), parseDateTime("2026-09-24T10:00:00+09:00", tokyo))
        assertEquals(tokyoAt(24, 10), parseDateTime("2026-09-23T20:00:00-05:00", tokyo))
        assertEquals(tokyoAt(24, 0), parseDateTime("2026-09-23T15:00:00.000Z", tokyo))
        assertEquals(tokyoAt(24, 0), parseDateTime("2026-09-23T15:00Z", tokyo))
    }

    @Test
    fun parseLocalDateTimeInGivenZone() {
        assertEquals(tokyoAt(24, 10, 30), parseDateTime("2026-09-24T10:30", tokyo))
        assertEquals(tokyoAt(24, 10, 30), parseDateTime("2026-09-24T10:30:00", tokyo))
    }

    @Test
    fun parseFallsBackToLeadingDate() {
        // 形の崩れた入力は、従来どおり先頭 10 文字の日付（UTC 0 時）として読む。
        assertEquals(tokyoAt(24, 9), parseDateTime("2026-09-24 10:00:00", tokyo))
        assertEquals(tokyoAt(24, 9), parseDateTime("2026-09-24T25:00", tokyo))
    }

    @Test
    fun parseRejectsInvalidValues() {
        assertThrows(DateTimeParseException::class.java) { parseDateTime("", tokyo) }
        assertThrows(DateTimeParseException::class.java) { parseDateTime("not a date", tokyo) }
        assertThrows(DateTimeParseException::class.java) { parseDateTime("2026-13-45", tokyo) }
    }

    @Test
    fun calendarGridStartsOnSundayWith42Days() {
        val days = monthGridDays(YearMonth.of(2026, 9).atDay(1)) // 2026-09-01 は火曜
        assertEquals(42, days.size)
        assertEquals("2026-08-30", days.first().toString())
        assertEquals("2026-10-10", days.last().toString())
    }

    @Test
    fun archiveDaysAndLabels() {
        assertEquals("2026年12月2日（水）", archiveDayLabel("2026-12-02"))
        val days = listOf("2026-12-03", "2026-12-01", "2026-11-28")
        assertEquals("今日より前の最新の日", "2026-12-01", defaultArchiveDay(days, "2026-12-03"))
        assertEquals("2026-12-03", defaultArchiveDay(listOf("2026-12-03"), "2026-12-03"))
        assertEquals(null, defaultArchiveDay(emptyList(), "2026-12-03"))
        assertEquals("2026-12-02", epochMillisToDay(dayToEpochMillis("2026-12-02")))
    }

    @Test
    fun `カードの日付は YYYY-MM-DD の実在する日だけを受け取る`() {
        assertEquals(LocalDate.of(2026, 12, 30), dayFromKey("2026-12-30"))
        listOf(null, "", "2026-12", "2026-12-30T09:00", "2026-1-5", "2026-02-30", "abcd-ef-gh").forEach {
            assertNull(it, dayFromKey(it))
        }
    }
}
