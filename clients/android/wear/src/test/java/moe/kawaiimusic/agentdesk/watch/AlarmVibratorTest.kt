package moe.kawaiimusic.agentdesk.watch

import org.junit.Assert.assertArrayEquals
import org.junit.Test

class AlarmVibratorTest {
    @Test
    fun alternatesVibrationAndRest() {
        assertArrayEquals(longArrayOf(0, 800, 600), AlarmVibrator.timings(cycles = 1))
        assertArrayEquals(longArrayOf(0, 800, 600, 800, 600), AlarmVibrator.timings(cycles = 2))
    }
}
