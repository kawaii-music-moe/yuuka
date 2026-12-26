package moe.kawaiimusic.agentdesk.util

import kotlinx.coroutines.CancellationException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import java.io.IOException

class FailuresTest {
    @Test
    fun `attempt は成功したら結果を、失敗したら onFailure の結果を返す`() {
        assertEquals("ok", attempt(onFailure = { "failed" }) { "ok" })
        assertEquals("offline", attempt(onFailure = { it.message }) { throw IOException("offline") })
    }

    @Test
    fun `キャンセルは onFailure を呼ばずにそのまま投げる`() {
        var called = false
        assertThrows(CancellationException::class.java) {
            attempt(onFailure = { called = true }) { throw CancellationException() }
        }
        assertEquals(false, called)
        assertThrows(CancellationException::class.java) { ignoringFailure { throw CancellationException() } }
    }

    @Test
    fun `ignoringFailure は失敗したら null を返す`() {
        assertEquals(1, ignoringFailure { 1 })
        assertNull(ignoringFailure { throw IOException() })
    }
}
