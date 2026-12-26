package moe.kawaiimusic.agentdesk.util

import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatRole
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatQuoteTest {
    private fun message(id: String, content: String) = ChatMessage(id, ChatRole.Agent, content, "2026-12-27T00:00:00Z")

    @Test
    fun `引用は Markdown の記号を落として 1 行にする`() {
        val quote = quoteOf(message("1", "## 予定\n\n- **歯医者** 14:00\n- [地図](https://x)"))
        assertEquals("予定 歯医者 14:00 地図", quoteText(quote))
    }

    @Test
    fun `本文が無ければ添付とみなす`() {
        assertEquals("[添付ファイル]", quoteText(quoteOf(message("1", ""))))
    }

    @Test
    fun `長い本文は文字の途中で切らない`() {
        assertEquals("😀".repeat(160), quoteOf(message("1", "😀".repeat(200))).content)
    }

    @Test
    fun `送信中の仮の発言には返信できない`() {
        assertTrue(canReplyTo(message("12", "a")))
        assertFalse(canReplyTo(message("local-1", "a")))
    }
}
