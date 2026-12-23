package moe.kawaiimusic.agentdesk.watch

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class WearCodecTest {
    @Test
    fun roundTripsChatReply() {
        val reply = WatchChatReply(requestId = "r1", agentName = "ユウカ", text = "こんにちは", speech = "こんにちは")
        assertEquals(reply, decode(WatchChatReply.serializer(), encode(WatchChatReply.serializer(), reply)))
    }

    @Test
    fun roundTripsAlarmText() {
        val alarm = WatchAlarm(3, "07:00", "起床", true, 10)
        assertEquals(alarm, decodeText(WatchAlarm.serializer(), encodeText(WatchAlarm.serializer(), alarm)))
    }

    @Test
    fun ignoresBrokenPayloads() {
        assertNull(decode(WatchAlarm.serializer(), "not json".toByteArray()))
    }

    @Test
    fun acceptsUnknownFieldsFromNewerPhoneApp() {
        val json = """{"id":3,"time":"07:00","label":"","vibrate":true,"snoozeMinutes":10,"extra":1}"""
        assertEquals(WatchAlarm(3, "07:00", "", true, 10), decode(WatchAlarm.serializer(), json.toByteArray()))
    }
}
