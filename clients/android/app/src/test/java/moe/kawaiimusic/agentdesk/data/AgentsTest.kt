package moe.kawaiimusic.agentdesk.data

import org.junit.Assert.assertEquals
import org.junit.Test

class AgentsTest {
    @Test
    fun systemAgentIsNotSwitchable() {
        val bots = listOf(Agent("system_default", "Yuuka"), Agent("b1", "秘書"), Agent("b2", "家計"))
        assertEquals(listOf("b1", "b2"), toAgents(bots).map { it.id })
    }

    @Test
    fun botIdIsAppendedToClientPaths() {
        assertEquals("/api/client/todos?botId=b1", withAgent("/api/client/todos", "b1"))
        assertEquals("/api/client/finance/summary?month=2026-09&botId=a%26b", withAgent("/api/client/finance/summary?month=2026-09", "a&b"))
    }
}
