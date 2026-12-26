package moe.kawaiimusic.agentdesk.data

import kotlinx.coroutines.test.runTest
import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Test

class ApiClientTest {
    private lateinit var server: MockWebServer

    @Before
    fun setUp() {
        server = MockWebServer().apply { start() }
    }

    @After
    fun tearDown() = server.shutdown()

    private fun client(token: String? = "tok") = ApiClient(server.url("/").toString(), tokenProvider = { token })

    @Test
    fun sendsBearerTokenAndDecodesContract() = runTest {
        server.enqueue(MockResponse().setBody("""[{"id":"1","title":"牛乳","completed":false,"list":"個人","extra":1}]"""))
        val todos = HttpAgentGateway(client()) { "bot 1" }.listTodos()
        assertEquals("牛乳", todos.single().title)
        val request = server.takeRequest()
        assertEquals("/api/client/todos?botId=bot+1", request.path)
        assertEquals("Bearer tok", request.getHeader("Authorization"))
    }

    @Test
    fun convertsJsonOffTheCallersThread() = runTest {
        server.enqueue(MockResponse().setBody("\"probe\""))
        val sent = ThreadProbe()
        val received = client().send<ThreadProbe, ThreadProbe>("POST", "/api/x", sent)
        val caller = Thread.currentThread()
        listOf(sent, received).forEach {
            assertNotNull(it.convertedOn)
            assertNotEquals(caller, it.convertedOn)
        }
    }

    @Test
    fun exposesServerMessageOnRejection() = runTest {
        server.enqueue(MockResponse().setResponseCode(409).setBody("""{"message":"前の応答を処理中です。"}"""))
        try {
            HttpAgentGateway(client()).sendChatMessage("hi")
            fail("expected ApiException")
        } catch (e: ApiException) {
            assertEquals(409, e.status)
            assertEquals("前の応答を処理中です。", e.serverMessage)
        }
        assertEquals("""{"content":"hi","attachments":[]}""", server.takeRequest().body.readUtf8())
    }

    @Test
    fun sendsTheReplyTargetAndReturnsTheStoredId() = runTest {
        server.enqueue(MockResponse().setResponseCode(202).setBody("""{"status":"pending","sinceId":"13","messageId":"13"}"""))
        val accepted = HttpAgentGateway(client()).postChatMessage("hi", replyToId = "12")
        assertEquals("13", accepted.messageId)
        assertEquals("""{"content":"hi","attachments":[],"replyToId":"12"}""", server.takeRequest().body.readUtf8())
    }

    @Test
    fun readsTheSelectedAgentsVoice() = runTest {
        server.enqueue(MockResponse().setBody("null"))
        server.enqueue(
            MockResponse().setBody(
                """{"id":"7","name":"ゆうか","caption":"","source":"design","seconds":0,"speakerModel":"irodori-v4.1-small-mf","tokens":1,"mask":[true],"active":true,"createdAt":"2026-12-07 10:00:00","updatedAt":"2026-12-07 10:00:00"}""",
            ),
        )
        val gateway = HttpAgentGateway(client()) { "bot_a" }
        assertNull(gateway.getAgentVoice())
        val voice = gateway.getAgentVoice()
        assertEquals("ゆうか", voice?.name)
        assertEquals(true, voice?.active)
        assertEquals("/api/client/voice?botId=bot_a", server.takeRequest().path)
        assertEquals("/api/client/voice?botId=bot_a", server.takeRequest().path)
    }

    @Test
    fun currentUserIsNullOn401() = runTest {
        server.enqueue(MockResponse().setResponseCode(401))
        assertNull(HttpAgentGateway(client()).getCurrentUser())
    }

    @Test
    fun deviceFlowRequestsAreUnauthenticatedAndHandleExpiry() = runTest {
        server.enqueue(
            MockResponse().setBody(
                """{"device_code":"d","user_code":"ABCD-EFGH","verification_uri":"x/device","verification_uri_complete":"x/device?code=ABCD-EFGH","interval":1,"expires_in":600}""",
            ),
        )
        server.enqueue(MockResponse().setBody("""{"error":"authorization_pending"}"""))
        server.enqueue(MockResponse().setResponseCode(410).setBody("""{"error":"expired_token"}"""))
        val auth = DeviceAuth(client())
        val code = auth.requestCode("Pixel")
        assertEquals("ABCD-EFGH", code.user_code)
        try {
            auth.awaitToken(code)
            fail("expected expiry")
        } catch (_: DeviceCodeExpiredException) {
        }
        val first = server.takeRequest()
        assertNull(first.getHeader("Authorization"))
        assertEquals("""{"client":"android","device_name":"Pixel"}""", first.body.readUtf8())
    }

    @Test
    fun parseBaseNormalizesOrigin() {
        assertEquals("https://agent.example.com/", ApiClient.parseBase("agent.example.com/").toString())
        assertEquals("http://10.0.2.2:7854/", ApiClient.parseBase("http://10.0.2.2:7854/chat?x=1").toString())
    }
}

/** JSON との変換が行われたスレッドを覚える（中身は使わない）。 */
@Serializable(with = ThreadProbeSerializer::class)
private class ThreadProbe(var convertedOn: Thread? = null)

private object ThreadProbeSerializer : KSerializer<ThreadProbe> {
    override val descriptor = PrimitiveSerialDescriptor("ThreadProbe", PrimitiveKind.STRING)

    override fun serialize(encoder: Encoder, value: ThreadProbe) {
        value.convertedOn = Thread.currentThread()
        encoder.encodeString("probe")
    }

    override fun deserialize(decoder: Decoder): ThreadProbe {
        decoder.decodeString()
        return ThreadProbe(Thread.currentThread())
    }
}
