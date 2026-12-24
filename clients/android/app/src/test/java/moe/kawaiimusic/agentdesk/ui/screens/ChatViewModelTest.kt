package moe.kawaiimusic.agentdesk.ui.screens

import android.content.ContentResolver
import androidx.lifecycle.ViewModelStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import moe.kawaiimusic.agentdesk.FakeContext
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.ApiClient
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatActivityListener
import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatPollTick
import moe.kawaiimusic.agentdesk.data.ChatRole
import moe.kawaiimusic.agentdesk.device.ChatSignals
import moe.kawaiimusic.agentdesk.util.ChatReadStore
import moe.kawaiimusic.agentdesk.voice.ChatReplySpeaker
import moe.kawaiimusic.agentdesk.voice.SpeechInput
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.lang.reflect.Proxy

@OptIn(ExperimentalCoroutinesApi::class)
class ChatViewModelTest {
    private val main = StandardTestDispatcher()
    private val context = FakeContext()

    /** 開いたことのあるチャット（切り替えた後も残る）。テストの終わりにまとめて片付ける。 */
    private val opened = ViewModelStore()

    @Before
    fun setUp() = Dispatchers.setMain(main)

    @After
    fun tearDown() {
        opened.clear()
        main.scheduler.runCurrent()
        Dispatchers.resetMain()
    }

    private fun open(agentId: String, gateway: AgentGateway): ChatViewModel {
        val viewModel = ChatViewModel(
            agentId = agentId,
            gateway = gateway,
            resolver = object : ContentResolver(context) {},
            speech = SpeechInput(context),
            readStore = ChatReadStore(context, agentId),
            replySpeaker = ChatReplySpeaker(context, gateway, ApiClient("http://localhost", tokenProvider = { null })),
        )
        opened.put(agentId, viewModel)
        main.scheduler.runCurrent()
        return viewModel
    }

    private fun ChatViewModel.contents() = messages.map { it.content }

    @Test
    fun `別のエージェントのお知らせでは読み直さない`() {
        val gateway = FakeGateway(message("1", ChatRole.Agent, "おはよう"))
        val chat = open("a", gateway)
        gateway.today += message("2", ChatRole.Agent, "お知らせ")

        ChatSignals.emitNotice("b")
        main.scheduler.runCurrent()
        assertEquals(listOf("おはよう"), chat.contents())

        ChatSignals.emitNotice("a")
        main.scheduler.runCurrent()
        assertEquals(listOf("おはよう", "お知らせ"), chat.contents())
    }

    @Test
    fun `どのエージェントの分か分からないお知らせでは、自分の履歴を読み直す`() {
        val gateway = FakeGateway(message("1", ChatRole.Agent, "おはよう"))
        val chat = open("a", gateway)
        gateway.today += message("2", ChatRole.Agent, "お知らせ")

        ChatSignals.emitNotice("")
        main.scheduler.runCurrent()
        assertEquals(listOf("おはよう", "お知らせ"), chat.contents())
    }

    @Test
    fun `履歴の取得に失敗しても、後で読み直せたら案内を消す`() {
        val gateway = FakeGateway(message("1", ChatRole.Agent, "おはよう"))
        gateway.offline = true
        val chat = open("a", gateway)
        assertEquals("チャット履歴を取得できません。", chat.error)

        gateway.offline = false
        ChatSignals.emitNotice("a")
        main.scheduler.runCurrent()
        assertEquals("", chat.error)
        assertEquals(listOf("おはよう"), chat.contents())
    }

    @Test
    fun `応答を待つ間に別のエージェントを開いても、返事はそれぞれのチャットにだけ出る`() {
        // 直近が自分の発言なので、どちらも開くと応答待ちになる。
        val gatewayA = FakeGateway(message("1", ChatRole.User, "A への質問"))
        val gatewayB = FakeGateway(message("2", ChatRole.User, "B への質問"))
        val a = open("a", gatewayA)
        val b = open("b", gatewayB)
        assertTrue(a.sending && b.sending)

        gatewayB.reply.complete(message("3", ChatRole.Agent, "B の返事"))
        main.scheduler.runCurrent()
        assertEquals(listOf("A への質問"), a.contents())
        assertEquals(listOf("B への質問", "B の返事"), b.contents())

        gatewayA.reply.complete(message("4", ChatRole.Agent, "A の返事"))
        main.scheduler.runCurrent()
        assertEquals(listOf("A への質問", "A の返事"), a.contents())
        assertEquals(listOf("B への質問", "B の返事"), b.contents())
    }
}

private fun message(id: String, role: ChatRole, content: String) = ChatMessage(id, role, content, "2026-12-24T00:00:00Z")

/** テストで使わない呼び出し（来たら失敗させる）。 */
private val unexpected = Proxy.newProxyInstance(AgentGateway::class.java.classLoader, arrayOf(AgentGateway::class.java)) { _, method, _ ->
    throw AssertionError("想定していない呼び出し: ${method.name}")
} as AgentGateway

/** 1 つの Bot のチャットの履歴（[today]）と、応答待ちの返事（[reply]）。 */
private class FakeGateway(first: ChatMessage) : AgentGateway by unexpected {
    var today = listOf(first)
    var offline = false
    val reply = CompletableDeferred<ChatMessage>()

    override suspend fun listChatMessages(date: String?): List<ChatMessage> =
        if (offline) throw ApiException("Network error") else today

    override suspend fun waitForChatReply(sinceId: String, onTick: ChatPollTick?, onActivity: ChatActivityListener?): ChatMessage = reply.await()
}
