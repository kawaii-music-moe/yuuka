package moe.kawaiimusic.agentdesk.ui.screens

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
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

    @Test
    fun `取り消した読み込みが後から終わっても、次の読み込みの表示を消さない`() = runTest {
        val page = PageLoad()
        val release = CompletableDeferred<Unit>()
        val old = launch { page.load("取得できません。") { withContext(NonCancellable) { release.await() } } }
        yield()
        old.cancel()
        val next = launch { page.load("取得できません。") { awaitCancellation() } }
        yield()
        release.complete(Unit)
        old.join()
        assertTrue(page.loading)
        next.cancelAndJoin()
        assertFalse(page.loading)
    }
}
