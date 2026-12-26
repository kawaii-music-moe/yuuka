package moe.kawaiimusic.agentdesk.wear

import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withTimeout
import moe.kawaiimusic.agentdesk.data.Agent
import moe.kawaiimusic.agentdesk.data.ApiException
import org.junit.Assert.assertEquals
import org.junit.Test

class PhoneWearServiceTest {
    private val unknown = PhoneStatus(loggedIn = true, agentUnknown = true)

    @Test
    fun answersWithNameOnceTheListIsLoaded() = runTest {
        var name: String? = null
        assertEquals(PhoneStatus(loggedIn = true, agentName = "ユウカ"), agentStatus({ name }) { name = "ユウカ" })
        // もう分かっていれば取り直さない。
        assertEquals(PhoneStatus(loggedIn = true, agentName = "ユウカ"), agentStatus({ name }) { throw AssertionError("取り直した") })
    }

    @Test
    fun tellsThatNoAgentIsSelected() = runTest {
        assertEquals(PhoneStatus(loggedIn = true), agentStatus({ null }) {})
    }

    /** サーバーにつながらなくても（接続の上限は 15 秒）、時計が待つのをやめる前に答える。 */
    @Test
    fun answersInTimeEvenWhenTheServerIsUnreachable() = runTest {
        assertEquals(unknown, withTimeout(8_000) { agentStatus({ null }) { delay(15_000) } })
        assertEquals(unknown, agentStatus({ null }) { throw ApiException("offline") })
    }

    /** 起動直後の「まだ分からない」は送らず、切り替えとログアウトは送る。 */
    @Test
    fun announcesEveryAgentChange() = runTest {
        val sent = mutableListOf<String?>()
        announceAgentChanges(
            flowOf(null, Agent("b1", "秘書"), Agent("b2", "家計"), null),
            status = { PhoneStatus(loggedIn = it != null, agentName = it?.name) },
            send = { sent += it.agentName },
        )
        assertEquals(listOf("秘書", "家計", null), sent)
    }
}
