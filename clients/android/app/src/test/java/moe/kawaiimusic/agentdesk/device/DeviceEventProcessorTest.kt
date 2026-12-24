package moe.kawaiimusic.agentdesk.device

import kotlinx.coroutines.delay
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.Assert.assertEquals
import org.junit.Test

class DeviceEventProcessorTest {
    private val steps = mutableListOf<String>()

    private suspend fun handle(vararg events: DeviceEvent, onHandle: suspend (DeviceEvent) -> Unit = {}, onReport: suspend () -> Unit = {}) {
        PollResponse("ab12", cursor = 9, events = events.toList()).handleEach(
            handle = {
                onHandle(it)
                steps += "handle ${it.seq}"
                if (it.kind == DeviceEvent.COMMAND) CommandResult(ok = true) else null
            },
            saveCursor = { steps += "save $it" },
            report = { event, _ ->
                onReport()
                steps += "report ${event.seq}"
            },
        )
    }

    @Test
    fun advancesCursorAfterEachEvent() = runTest {
        handle(DeviceEvent(5, DeviceEvent.NOTIFICATION), DeviceEvent(6, DeviceEvent.COMMAND, id = "c0"))
        assertEquals(listOf("handle 5", "save 5", "handle 6", "save 6", "report 6", "save 9"), steps)
    }

    /** 位置情報の取得が長引いて打ち切られても、その前のお知らせは済んだことになる。 */
    @Test
    fun keepsFinishedEventsWhenCutOffWhileHandling() = runTest {
        withTimeoutOrNull(18_000) {
            handle(
                DeviceEvent(5, DeviceEvent.NOTIFICATION),
                DeviceEvent(6, DeviceEvent.COMMAND, id = "c0"),
                onHandle = { if (it.kind == DeviceEvent.COMMAND) delay(20_000) },
            )
        }
        assertEquals(listOf("handle 5", "save 5"), steps)
    }

    /** 結果を返す途中で打ち切られても、済んだコマンド（アラームの登録など）を次回もう一度実行しない。 */
    @Test
    fun doesNotRepeatCommandWhenCutOffWhileReporting() = runTest {
        withTimeoutOrNull(18_000) {
            handle(DeviceEvent(6, DeviceEvent.COMMAND, id = "c0"), onReport = { delay(20_000) })
        }
        assertEquals(listOf("handle 6", "save 6"), steps)
    }
}
