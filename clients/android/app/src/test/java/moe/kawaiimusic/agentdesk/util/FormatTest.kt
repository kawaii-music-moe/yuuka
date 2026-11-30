package moe.kawaiimusic.agentdesk.util

import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.ZoneId
import java.time.YearMonth
import moe.kawaiimusic.agentdesk.ui.screens.calendarDays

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
        val days = calendarDays(YearMonth.of(2026, 9)) // 2026-09-01 は火曜
        assertEquals(42, days.size)
        assertEquals("2026-08-30", days.first().toString())
        assertEquals("2026-10-10", days.last().toString())
    }
}
