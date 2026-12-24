package moe.kawaiimusic.agentdesk.voice

import moe.kawaiimusic.agentdesk.FakeContext
import org.junit.Assert.assertEquals
import org.junit.Test

class VoiceModelTest {
    @Test
    fun `選んだ話す速さは、開き直しても同じ選択肢になる`() {
        val context = FakeContext()
        SPEEDS.forEach { (speed, _) ->
            VoicePreferences(context).speed = speed
            assertEquals(speed, VoicePreferences(context).speed, 0.0)
        }
    }

    @Test
    fun `まだ選んでいなければ「ふつう」、選択肢に無い値なら一番近いものにする`() {
        assertEquals("ふつう", SPEEDS.first { it.first == VoicePreferences(FakeContext()).speed }.second)
        assertEquals(1.2, savedSpeed(1.5f), 0.0)
        assertEquals(0.93, savedSpeed(0.95f), 0.0)
    }
}
