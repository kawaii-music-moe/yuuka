package moe.kawaiimusic.agentdesk.util

import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.ZoneId
import java.time.YearMonth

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
}
