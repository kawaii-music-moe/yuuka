package moe.kawaiimusic.agentdesk.util

import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatRole
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ChatUnreadTest {
    private fun message(id: String, role: ChatRole) = ChatMessage(id, role, "", "2026-12-07T00:00:00Z")

    private val today = listOf(
        message("9", ChatRole.User),
        message("10", ChatRole.Agent),
        message("11", ChatRole.User),
        message("12", ChatRole.Agent),
        message("13", ChatRole.Agent),
    )

    @Test
    fun readsSavedIdsAsNumbers() {
        assertEquals(42L, messageSeq("42"))
        assertNull(messageSeq("local-1700000000000"))
        assertNull(messageSeq(""))
    }

    @Test
    fun firstUnreadIsTheFirstAgentMessageAfterTheLastRead() {
        assertEquals("12", firstUnreadMessage(today, 10)?.id)
    }

    @Test
    fun idsAreComparedAsNumbers() {
        assertEquals("10", firstUnreadMessage(today, 9)?.id)
    }

    @Test
    fun ownMessagesAreNotUnread() {
        assertNull(firstUnreadMessage(listOf(message("20", ChatRole.User)), 10))
    }

    @Test
    fun noUnreadWhenEverythingIsRead() {
        assertNull(firstUnreadMessage(today, 13))
    }

    @Test
    fun yesterdaysReadPositionIsBeforeAllOfToday() {
        assertEquals("10", firstUnreadMessage(today, 3)?.id)
    }

    @Test
    fun showsTheLatestWhenNothingWasReadOnThisDevice() {
        assertNull(firstUnreadMessage(today, null))
    }

    @Test
    fun unsavedMessagesAreIgnored() {
        assertNull(firstUnreadMessage(listOf(message("local-1", ChatRole.Agent)), 1))
        assertEquals(3L, advanceReadId(3, listOf("local-99")))
    }

    @Test
    fun readPositionMovesToTheNewestSeenMessage() {
        assertEquals(12L, advanceReadId(10, listOf("9", "12", "11")))
        assertEquals(5L, advanceReadId(null, listOf("5")))
        assertNull(advanceReadId(null, emptyList()))
    }

    @Test
    fun readPositionNeverMovesBack() {
        assertEquals(20L, advanceReadId(20, listOf("12", "13")))
    }
}
