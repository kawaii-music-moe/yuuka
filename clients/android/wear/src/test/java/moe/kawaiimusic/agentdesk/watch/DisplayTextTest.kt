package moe.kawaiimusic.agentdesk.watch

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class DisplayTextTest {
    @Test
    fun stripsMarkdownMarks() {
        val text = "# 予定\n- **10:00** 会議\n- [資料](https://example.com)\n\n\n\n`code`"
        assertEquals("予定\n・10:00 会議\n・資料\n\ncode", displayText(text))
    }

    @Test
    fun replacesCodeBlocks() {
        assertEquals("例:\n（コードはスマホで）", displayText("例:\n```kotlin\nval x = 1\n```"))
    }

    @Test
    fun namesUnlabeledAlarm() {
        assertEquals("アラーム", WatchAlarm(1, "07:00", " ", true, 10).displayLabel)
        assertEquals("起床", WatchAlarm(1, "07:00", "起床", true, 10).displayLabel)
    }

    @Test
    fun fallsBackToDefaultFailureMessage() {
        assertEquals("送れませんでした。", WatchChatStatus("r1", WatchChatStatus.ERROR).failureMessage)
        assertEquals("ログインしてください", WatchChatStatus("r1", WatchChatStatus.ERROR, "ログインしてください").failureMessage)
    }
}

class ProtocolTest {
    @Test
    fun roundTripsChatReply() {
        val reply = WatchChatReply(requestId = "r1", agentName = "ユウカ", text = "こんにちは", speech = "こんにちは")
        assertEquals(reply, decode(WatchChatReply.serializer(), encode(WatchChatReply.serializer(), reply)))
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
