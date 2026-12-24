package moe.kawaiimusic.agentdesk

import kotlinx.coroutines.test.runTest
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test

class AppContainerTest {
    private lateinit var server: MockWebServer

    @Before
    fun setUp() {
        server = MockWebServer().apply { start() }
    }

    @After
    fun tearDown() = server.shutdown()

    @Test
    fun `応答を待つ間に別のエージェントへ切り替えても、元のエージェントの返事を受け取る`() = runTest {
        // 発言の ID は全エージェントで通し番号なので、切り替えた先の返事も「待っている発言より後」に見える。
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val bot = request.requestUrl?.queryParameter("botId")
                return MockResponse().setBody("""[{"id":"11","role":"agent","content":"$bot の返事","createdAt":"2026-12-24T00:00:00Z"}]""")
            }
        }
        val container = AppContainer(FakeContext(), server.url("/").toString())
        container.agentStore.select("a")

        val reply = container.gatewayFor(container.agentStore.selectedId)
            .waitForChatReply("10", onTick = { _, _ -> container.agentStore.select("b") })

        assertEquals("b", container.agentStore.selectedId)
        assertEquals("a の返事", reply.content)
    }
}
