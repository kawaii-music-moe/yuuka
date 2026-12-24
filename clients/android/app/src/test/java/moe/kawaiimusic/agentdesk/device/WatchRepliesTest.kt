package moe.kawaiimusic.agentdesk.device

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** 記録はプロセスで 1 つなので、テストごとに違う Bot を使う。 */
class WatchRepliesTest {
    private val none = emptyList<String>()

    @Test
    fun leavesOtherRepliesToTheNormalNotification() {
        WatchReplies.start("r1", "watch-bot")
        assertFalse(WatchReplies.take("phone-bot", "はい"))
        WatchReplies.finish("r1", reply = null)
        assertFalse(WatchReplies.take("watch-bot", "はい"))
    }

    @Test
    fun announcesOnceWhenTheEventComesFirst() {
        WatchReplies.start("r2", "event-first")
        assertTrue(WatchReplies.take("event-first", "はい"))
        assertEquals(none, WatchReplies.finish("r2", reply = " はい\n"))
        // 次の返事は、ふつうに通知する。
        assertFalse(WatchReplies.take("event-first", "はい"))
    }

    @Test
    fun announcesOnceWhenTheWorkerFinishesFirst() {
        WatchReplies.start("r3", "worker-first")
        assertEquals(none, WatchReplies.finish("r3", reply = "長い返事の全文です"))
        // 別の返事は通知し、遅れて届いた同じ返事だけを捨てる（長い返事は先頭だけが届く）。
        assertFalse(WatchReplies.take("worker-first", "別の返事"))
        assertTrue(WatchReplies.take("worker-first", "長い返事の…"))
        assertFalse(WatchReplies.take("worker-first", "長い返事の…"))
    }

    /** 作業が返事を受け取れずに終わっても、届いていた返事の通知が 0 回にならない。 */
    @Test
    fun returnsHeldRepliesWhenTheWorkerCouldNotAnnounce() {
        WatchReplies.start("r4", "worker-stopped")
        assertTrue(WatchReplies.take("worker-stopped", "はい"))
        assertEquals(listOf("はい"), WatchReplies.finish("r4", reply = null))
    }

    /** 時計の指示より前の返事が遅れて届き、預かってしまっても、捨てずに知らせる。 */
    @Test
    fun returnsHeldRepliesToOtherInstructions() {
        WatchReplies.start("r5", "late-event")
        assertTrue(WatchReplies.take("late-event", "前の返事"))
        assertTrue(WatchReplies.take("late-event", "時計への返事"))
        assertEquals(listOf("前の返事"), WatchReplies.finish("r5", reply = "時計への返事"))
    }
}
