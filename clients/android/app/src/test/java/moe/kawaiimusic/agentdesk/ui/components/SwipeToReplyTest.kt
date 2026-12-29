package moe.kawaiimusic.agentdesk.ui.components

import org.junit.Assert.assertEquals
import org.junit.Test

class SwipeToReplyTest {
    @Test
    fun `左へだけ動き、返信になる位置から先は重くなる`() {
        assertEquals(0f, swipeReplyOffset(30f, 100f), 0f)
        assertEquals(-60f, swipeReplyOffset(-60f, 100f), 0f)
        assertEquals(-110f, swipeReplyOffset(-140f, 100f), 0f)
    }
}
