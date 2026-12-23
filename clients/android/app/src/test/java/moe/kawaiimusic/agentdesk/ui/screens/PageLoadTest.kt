package moe.kawaiimusic.agentdesk.ui.screens

import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class PageLoadTest {
    @Test
    fun `失敗したら案内を出し、読み直して成功したら消す`() = runTest {
        val page = PageLoad()
        assertTrue(page.loading)
        page.load("取得できません。") { throw IOException("offline") }
        assertFalse(page.loading)
        assertEquals("取得できません。", page.error)
        page.load("取得できません。") {
            assertTrue(page.loading)
            assertEquals("", page.error)
        }
        assertFalse(page.loading)
        assertEquals("", page.error)
    }

    @Test
    fun `取り消されたときは案内を出さない`() = runTest {
        val page = PageLoad()
        val job = launch { page.load("取得できません。") { awaitCancellation() } }
        yield()
        assertTrue(page.loading)
        job.cancelAndJoin()
        assertFalse(page.loading)
        assertEquals("", page.error)
    }
}
