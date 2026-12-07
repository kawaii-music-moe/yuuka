package moe.kawaiimusic.agentdesk.data

import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

class ChatPollingTest {
    private fun msg(id: String, role: ChatRole) = ChatMessage(id = id, role = role, content = "c$id", createdAt = "2026-01-01T00:00:00Z")

    /** 仮想時計：sleep した分だけ now が進む。 */
    private class Clock {
        var now = 0L
        val sleeps = mutableListOf<Long>()
        suspend fun sleep(ms: Long) {
            sleeps += ms
            now += ms
        }
    }

    @Test
    fun isReplyAfterComparesNumerically() {
        assertTrue(isReplyAfter(msg("10", ChatRole.Agent), "9"))
        assertFalse(isReplyAfter(msg("9", ChatRole.Agent), "10"))
        assertFalse(isReplyAfter(msg("11", ChatRole.User), "10"))
        assertFalse(isReplyAfter(msg("local-1", ChatRole.Agent), "10"))
        // お知らせは返信ではない。
        assertFalse(isReplyAfter(msg("11", ChatRole.Agent).copy(notification = true), "10"))
    }

    @Test
    fun returnsFirstAgentReplyAfterSinceIdWithBackoff() = runTest {
        val clock = Clock()
        var calls = 0
        val reply = pollForChatReply(
            listMessages = {
                calls++
                if (calls < 3) listOf(msg("5", ChatRole.User)) else listOf(msg("5", ChatRole.User), msg("6", ChatRole.Agent))
            },
            sinceId = "5",
            sleep = clock::sleep,
            now = { clock.now },
        )
        assertEquals("6", reply.id)
        assertEquals(listOf(800L, 1200L, 1800L), clock.sleeps)
    }

    @Test
    fun keepsPollingThroughTransientErrorsButStopsOnAuthErrors() = runTest {
        val clock = Clock()
        var calls = 0
        val reply = pollForChatReply(
            listMessages = {
                calls++
                if (calls == 1) throw ApiException("network")
                listOf(msg("7", ChatRole.Agent))
            },
            sinceId = "6",
            sleep = clock::sleep,
            now = { clock.now },
        )
        assertEquals("7", reply.id)

        try {
            pollForChatReply(listMessages = { throw ApiException("401", status = 401) }, sinceId = "1", sleep = clock::sleep, now = { clock.now })
            fail("expected 401")
        } catch (e: ApiException) {
            assertEquals(401, e.status)
        }
    }

    @Test
    fun timesOutAfterMaxWait() = runTest {
        val clock = Clock()
        try {
            pollForChatReply(listMessages = { emptyList() }, sinceId = "1", maxWaitMs = 10_000, sleep = clock::sleep, now = { clock.now })
            fail("expected timeout")
        } catch (e: ChatReplyTimeoutException) {
            assertTrue(e.waitedMs >= 10_000)
        }
        assertTrue("delay is capped at 5s", clock.sleeps.all { it <= CHAT_POLL_MAX_DELAY_MS })
    }

    @Test
    fun reportsActivityEachPollAndIgnoresActivityErrors() = runTest {
        val clock = Clock()
        var calls = 0
        val seen = mutableListOf<ChatActivity>()
        val reply = pollForChatReply(
            listMessages = { if (calls < 3) emptyList() else listOf(msg("9", ChatRole.Agent)) },
            sinceId = "8",
            sleep = clock::sleep,
            now = { clock.now },
            getActivity = {
                calls++
                when (calls) {
                    1 -> ChatActivity("thinking")
                    2 -> throw ApiException("404", status = 404)
                    else -> ChatActivity("tool", "searchWeb")
                }
            },
            onActivity = { seen += it },
        )
        assertEquals("9", reply.id)
        assertEquals(listOf(ChatActivity("thinking"), ChatActivity("tool", "searchWeb")), seen)
    }

    @Test
    fun describesActivityWithAgentAndToolName() {
        assertEquals("searchWebを呼び出し中...", describeChatActivity("ユウカ", ChatActivity("tool", "searchWeb")))
        assertEquals("notion_searchを呼び出し中...", describeChatActivity("ユウカ", ChatActivity("tool", "notion_search")))
        assertEquals("ユウカが入力中...", describeChatActivity("ユウカ", ChatActivity("writing")))
        assertEquals("ユウカが入力中...", describeChatActivity("ユウカ", null))
        assertEquals("エージェントが入力中...", describeChatActivity(" ", ChatActivity("tool")))
    }
}
