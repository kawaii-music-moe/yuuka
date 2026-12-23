package moe.kawaiimusic.agentdesk.alarm

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.ZoneId
import java.time.ZonedDateTime

class AlarmTest {
    private val zone = ZoneId.of("Asia/Tokyo")

    // 2026-12-03 は木曜日。
    private fun at(day: Int, hour: Int, minute: Int = 0) = ZonedDateTime.of(2026, 12, day, hour, minute, 0, 0, zone)

    private fun millis(day: Int, hour: Int, minute: Int = 0) = at(day, hour, minute).toInstant().toEpochMilli()

    @Test
    fun oneShotRingsTodayOrTomorrow() {
        val alarm = Alarm(id = 1, hour = 7, minute = 30)
        assertEquals(millis(3, 7, 30), alarm.nextTrigger(at(3, 6)))
        assertEquals(millis(4, 7, 30), alarm.nextTrigger(at(3, 7, 30)))
        assertEquals(millis(4, 7, 30), alarm.nextTrigger(at(3, 22)))
    }

    @Test
    fun repeatingPicksTheNextMatchingWeekday() {
        // 月・金。木曜の夜なら翌日（金）、金曜の 8 時過ぎなら次の月曜。
        val alarm = Alarm(id = 1, hour = 8, minute = 0, days = listOf(1, 5))
        assertEquals(millis(4, 8), alarm.nextTrigger(at(3, 21)))
        assertEquals(millis(7, 8), alarm.nextTrigger(at(4, 8, 1)))
        // 今日（木）だけの繰り返しで時刻を過ぎていたら、1 週間後。
        val thursday = Alarm(id = 2, hour = 6, minute = 0, days = listOf(4))
        assertEquals(millis(10, 6), thursday.nextTrigger(at(3, 7)))
    }

    @Test
    fun datedAlarmRingsOnceAndExpires() {
        val alarm = Alarm(id = 1, hour = 9, minute = 0, date = "2026-12-24")
        assertEquals(millis(24, 9), alarm.nextTrigger(at(3, 12)))
        assertNull(alarm.copy(date = "2026-12-01").nextTrigger(at(3, 12)))
        assertNull(alarm.copy(date = "12/24").nextTrigger(at(3, 12)))
    }

    @Test
    fun disabledAlarmsDoNotRingAndSnoozeComesFirst() {
        val alarm = Alarm(id = 1, hour = 7, minute = 0, days = listOf(1, 2, 3, 4, 5))
        assertNull(alarm.copy(enabled = false).nextTrigger(at(3, 6)))
        val snoozed = alarm.copy(snoozedUntil = millis(3, 7, 10))
        assertEquals(millis(3, 7, 10), snoozed.nextTrigger(at(3, 7, 1)))
        // 過ぎたスヌーズは無視する。
        assertEquals(millis(4, 7), snoozed.nextTrigger(at(3, 7, 11)))
    }

    @Test
    fun afterRingingOneShotTurnsOffButRepeatingStays() {
        assertFalse(Alarm(id = 1, hour = 7, minute = 0).afterRinging().enabled)
        val repeating = Alarm(id = 1, hour = 7, minute = 0, days = listOf(1), snoozedUntil = 5).afterRinging()
        assertTrue(repeating.enabled)
        assertNull(repeating.snoozedUntil)
    }

    @Test
    fun displayLabelFallsBackToTheGenericName() {
        assertEquals("アラーム", Alarm(id = 1, hour = 7, minute = 0, label = " ").displayLabel)
        assertEquals("起床", Alarm(id = 1, hour = 7, minute = 0, label = "起床").displayLabel)
    }

    @Test
    fun repeatDescriptions() {
        assertEquals("1 回", Alarm(id = 1, hour = 0, minute = 0).repeatText())
        assertEquals("毎日", Alarm(id = 1, hour = 0, minute = 0, days = (1..7).toList()).repeatText())
        assertEquals("平日", Alarm(id = 1, hour = 0, minute = 0, days = listOf(5, 4, 3, 2, 1)).repeatText())
        assertEquals("月・水", Alarm(id = 1, hour = 0, minute = 0, days = listOf(3, 1)).repeatText())
        assertEquals("12/24 のみ", Alarm(id = 1, hour = 0, minute = 0, date = "2026-12-24").repeatText())
        assertEquals("12/24(木) 09:05", formatTrigger(millis(24, 9, 5), zone))
    }
}
