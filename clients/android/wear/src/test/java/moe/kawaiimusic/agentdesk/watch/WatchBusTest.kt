package moe.kawaiimusic.agentdesk.watch

import moe.kawaiimusic.agentdesk.wear.WatchChatReply
import moe.kawaiimusic.agentdesk.wear.WatchChatStatus
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WatchBusTest {
    @Test
    fun deliversOnlyWhileScreenIsAwaiting() {
        val status = ChatIncoming.Status(WatchChatStatus("bus-1", WatchChatStatus.ACCEPTED))
        val reply = ChatIncoming.Reply(WatchChatReply("bus-1", "ユウカ", "はい", "はい"))
        assertFalse(WatchBus.deliver(status))

        WatchBus.startAwaiting("bus-1")
        assertTrue(WatchBus.deliver(status))
        assertTrue(WatchBus.deliver(reply))
        assertFalse(WatchBus.deliver(ChatIncoming.Status(WatchChatStatus("bus-2", WatchChatStatus.ACCEPTED))))

        WatchBus.stopAwaiting("bus-1")
        assertFalse(WatchBus.deliver(reply))
    }
}
