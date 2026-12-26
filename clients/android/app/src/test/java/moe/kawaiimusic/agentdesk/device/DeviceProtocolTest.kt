package moe.kawaiimusic.agentdesk.device

import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import moe.kawaiimusic.agentdesk.data.AppJson
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class DeviceProtocolTest {
    @Test
    fun decodesServerEvents() {
        // crates/yuuka-device の PollResponse / EventEnvelope と同じ形。
        val raw = """
            {"bootId":"ab12","cursor":7,"events":[
              {"seq":5,"kind":"notification","title":"予定","body":"10時から会議","botId":"b1"},
              {"seq":6,"kind":"chatReply","botId":"b1","preview":"終わりました"},
              {"seq":7,"kind":"command","id":"c0ffee","name":"setAlarm","params":{"hour":7,"minute":0,"date":null,"days":[],"label":""}}
            ]}
        """.trimIndent()
        val response = AppJson.decodeFromString<PollResponse>(raw)
        assertEquals("ab12", response.bootId)
        assertEquals(7L, response.cursor)
        val (notice, reply, command) = response.events
        assertEquals(DeviceEvent.NOTIFICATION, notice.kind)
        assertEquals("10時から会議", notice.body)
        assertEquals("終わりました", reply.preview)
        assertEquals(DeviceEvent.COMMAND, command.kind)
        assertEquals("7", command.params?.get("hour")?.jsonPrimitive?.content)
        assertNull(notice.id)
    }

    @Test
    fun pollPathCarriesCursorOnlyWhenKnown() {
        assertEquals("/api/client/device/events?wait=45&caps=alarm%2Clocation", pollPath(null, null, 45, listOf("alarm", "location")))
        assertEquals("/api/client/device/events?wait=45&caps=alarm&boot=ab12&after=7", pollPath("ab12", 7, 45, listOf("alarm")))
    }

    @Test
    fun commandResultEncodesLikeTheServerExpects() {
        // サーバーの CommandResult（`ok`・`data`・`error`。`data` は省略可）。
        val json = AppJson.parseToJsonElement(AppJson.encodeToString(CommandResult.serializer(), CommandResult(ok = false, error = "オフです"))).jsonObject
        assertEquals("false", json["ok"]?.jsonPrimitive?.content)
        assertEquals("オフです", json["error"]?.jsonPrimitive?.content)
    }
}
