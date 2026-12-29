package moe.kawaiimusic.agentdesk.data

import kotlinx.coroutines.test.runTest
import moe.kawaiimusic.agentdesk.FakeContext
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.Assert.assertEquals
import org.junit.Test

class AgentsTest {
    @Test
    fun systemAgentIsNotSwitchable() {
        val bots = listOf(Agent("system_default", "Yuuka"), Agent("b1", "秘書"), Agent("b2", "家計"))
        assertEquals(listOf("b1", "b2"), toAgents(bots).map { it.id })
    }

    @Test
    fun listFetchedBeforeLogoutIsDiscarded() = runTest {
        val server = MockWebServer()
        val store = AgentStore(FakeContext())
        store.select("b1")
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                store.clear()
                return MockResponse().setBody("""{"bots":[{"id":"b1","name":"秘書"}]}""")
            }
        }
        store.refresh(ApiClient(server.url("/").toString(), tokenProvider = { "tok" }))
        assertEquals(emptyList<Agent>(), store.agents)
        assertEquals("", store.selectedId)
        server.shutdown()
    }

    @Test
    fun currentFollowsTheSelection() {
        val server = MockWebServer()
        server.enqueue(MockResponse().setBody("""{"bots":[{"id":"b1","name":"秘書"},{"id":"b2","name":"家計"}]}"""))
        val store = AgentStore(FakeContext())
        assertEquals(null, store.current.value)
        runTest { store.refresh(ApiClient(server.url("/").toString(), tokenProvider = { "tok" })) }
        assertEquals("秘書", store.current.value?.name)
        store.select("b2")
        assertEquals("家計", store.current.value?.name)
        store.clear()
        assertEquals(null, store.current.value)
        server.shutdown()
    }

    @Test
    fun botIdIsAppendedToClientPaths() {
        assertEquals("/api/client/todos?botId=b1", withAgent("/api/client/todos", "b1"))
        assertEquals("/api/client/finance/summary?month=2026-09&botId=a%26b", withAgent("/api/client/finance/summary?month=2026-09", "a&b"))
    }
}
