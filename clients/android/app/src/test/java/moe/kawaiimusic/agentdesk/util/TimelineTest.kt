package moe.kawaiimusic.agentdesk.util

import org.junit.Assert.assertEquals
import org.junit.Test

class TimelineTest {
    @Test
    fun formatsTheDayWithItsWeekday() {
        assertEquals("12/3(木)", timelineDayLabel("2026-12-03"))
    }

    @Test
    fun joinsTimesAndRoutesSkippingMissingParts() {
        assertEquals("09:00 〜 10:00", planTimeRange("09:00", "10:00"))
        assertEquals("10:00", planTimeRange(null, "10:00"))
        assertEquals("渋谷 → 新宿（山手線）", transitText("渋谷", "新宿", "山手線"))
        assertEquals("渋谷", transitText("渋谷", null, null))
    }

    @Test
    fun takesHourAndMinuteFromRecordedAt() {
        assertEquals("08:05", recordTime("2026-12-03 08:05:00"))
        assertEquals("", recordTime(null))
    }
}
