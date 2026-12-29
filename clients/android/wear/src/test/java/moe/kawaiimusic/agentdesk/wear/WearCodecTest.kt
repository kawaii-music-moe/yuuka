package moe.kawaiimusic.agentdesk.wear

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class WearCodecTest {
    @Test
    fun roundTripsChatReply() {
        val reply = WatchChatReply(requestId = "r1", agentName = "ユウカ", text = "こんにちは", speech = "こんにちは")
        assertEquals(reply, WearCodec.decode(WatchChatReply.serializer(), WearCodec.encode(WatchChatReply.serializer(), reply)))
    }

    @Test
    fun roundTripsAlarmText() {
        val alarm = WatchAlarm(3, "07:00", "起床", true, 10)
        assertEquals(alarm, WearCodec.decodeText(WatchAlarm.serializer(), WearCodec.encodeText(WatchAlarm.serializer(), alarm)))
    }

    /** スマホと時計は別々に更新されるので、入れ替え前のアプリと通じる形のまま変えない。 */
    @Test
    fun keepsWireFormat() {
        assertEquals(
            """{"requestId":"r1","text":"予定は","mode":"conversation"}""",
            WearCodec.encodeText(WatchChatRequest.serializer(), WatchChatRequest("r1", "予定は", WatchChatMode.CONVERSATION)),
        )
        // 前の版の時計が送る。
        assertEquals(
            """{"requestId":"r1","text":"予定は","mode":"notify"}""",
            WearCodec.encodeText(WatchChatRequest.serializer(), WatchChatRequest("r1", "予定は", WatchChatMode.NOTIFY)),
        )
        assertEquals(
            """{"requestId":"r1","state":"accepted"}""",
            WearCodec.encodeText(WatchChatStatus.serializer(), WatchChatStatus("r1", WatchChatStatus.ACCEPTED)),
        )
        assertEquals(
            """{"requestId":"r1","state":"error","message":"失敗"}""",
            WearCodec.encodeText(WatchChatStatus.serializer(), WatchChatStatus("r1", WatchChatStatus.ERROR, "失敗")),
        )
        assertEquals(
            """{"requestId":"r1","agentName":"ユウカ","text":"**はい**","speech":"はい"}""",
            WearCodec.encodeText(WatchChatReply.serializer(), WatchChatReply("r1", "ユウカ", "**はい**", "はい")),
        )
        assertEquals(
            """{"loggedIn":true,"agentName":"ユウカ"}""",
            WearCodec.encodeText(PhoneStatus.serializer(), PhoneStatus(loggedIn = true, agentName = "ユウカ")),
        )
        assertEquals("""{"loggedIn":false}""", WearCodec.encodeText(PhoneStatus.serializer(), PhoneStatus(loggedIn = false)))
        // 後から足した項目は、使うときだけ送る（知らない前の版は無視する）。
        assertEquals(
            """{"loggedIn":true,"agentUnknown":true}""",
            WearCodec.encodeText(PhoneStatus.serializer(), PhoneStatus(loggedIn = true, agentUnknown = true)),
        )
        assertEquals(
            """{"id":3,"time":"07:00","label":"","vibrate":true,"snoozeMinutes":10}""",
            WearCodec.encodeText(WatchAlarm.serializer(), WatchAlarm(3, "07:00", "", true, 10)),
        )
        assertEquals("""{"id":3}""", WearCodec.encodeText(WatchAlarmRef.serializer(), WatchAlarmRef(3)))
    }

    @Test
    fun ignoresBrokenPayloads() {
        assertNull(WearCodec.decode(WatchAlarm.serializer(), "not json".toByteArray()))
    }

    @Test
    fun acceptsUnknownFieldsFromNewerPhoneApp() {
        val json = """{"id":3,"time":"07:00","label":"","vibrate":true,"snoozeMinutes":10,"extra":1}"""
        assertEquals(WatchAlarm(3, "07:00", "", true, 10), WearCodec.decode(WatchAlarm.serializer(), json.toByteArray()))
    }
}
