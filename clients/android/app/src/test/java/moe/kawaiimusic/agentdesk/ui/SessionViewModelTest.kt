package moe.kawaiimusic.agentdesk.ui

import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelStore
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import moe.kawaiimusic.agentdesk.Account
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.SessionUser
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SessionViewModelTest {
    private val main = StandardTestDispatcher()
    private val activity = ViewModelStore()
    private val account = FakeAccount()

    @Before
    fun setUp() = Dispatchers.setMain(main)

    @After
    fun tearDown() {
        activity.clear()
        Dispatchers.resetMain()
    }

    private fun settle() = main.scheduler.advanceUntilIdle()

    /** アプリを開く（最初の onResume は、確かめ終わる前に来る）。 */
    private fun launch(): SessionViewModel {
        val viewModel = SessionViewModel(account)
        activity.put("session", viewModel)
        viewModel.loadAgents()
        settle()
        return viewModel
    }

    private fun SessionViewModel.userId() = (session as Session.SignedIn).user.discordId

    /** ログイン中の画面が置く ViewModel（チャットなど）。 */
    private fun SessionViewModel.openScreen() = OpenScreen().also { (session as Session.SignedIn).viewModelStore.put("chat", it) }

    private class OpenScreen : ViewModel() {
        var stopped = false
        override fun onCleared() {
            stopped = true
        }
    }

    @Test
    fun `起動時はエージェントの一覧を 1 回だけ取り、アプリに戻ったら取り直す`() {
        val viewModel = launch()
        assertEquals("suki", viewModel.userId())
        assertEquals(listOf("agents"), account.calls)

        viewModel.loadAgents()
        settle()
        assertEquals(listOf("agents", "agents"), account.calls)
    }

    @Test
    fun `圏外でアプリに戻っても、表示中の画面を残す`() {
        val viewModel = launch()
        val screen = viewModel.openScreen()
        account.failure = ApiException("Network error")
        viewModel.loadAgents()
        settle()
        assertEquals("suki", viewModel.userId())
        assertFalse(screen.stopped)
    }

    @Test
    fun `トークンが無ければログイン画面を出す`() {
        account.token = null
        assertEquals(Session.SignedOut, launch().session)
        assertEquals(emptyList<String>(), account.calls)
    }

    @Test
    fun `起動時にトークンが失効していたら、前の人のデータを消してログイン画面を出す`() {
        account.user = null
        assertEquals(Session.SignedOut, launch().session)
        assertEquals("clear", account.calls.last())
    }

    @Test
    fun `確かめられなければ再試行できる`() {
        account.failure = ApiException("Network error")
        val viewModel = launch()
        assertEquals(Session.Error, viewModel.session)

        account.failure = null
        viewModel.check()
        settle()
        assertEquals("suki", viewModel.userId())
        assertFalse("clear" in account.calls)
    }

    @Test
    fun `一覧だけ取れなくても画面を出し、もう一度取る`() {
        account.agentsFailure = ApiException("busy", status = 503)
        val viewModel = launch()
        assertEquals("suki", viewModel.userId())
        assertEquals(listOf("agents", "agents"), account.calls)
        assertEquals("エージェントの一覧を取得できませんでした。", viewModel.agentsLoad.error)
    }

    @Test
    fun `ログアウトは、画面を止めてから、トークンを失効させ、データを消す`() {
        val viewModel = launch()
        val screen = viewModel.openScreen()
        account.calls.clear()

        viewModel.signOut()
        viewModel.signOut()
        assertTrue(screen.stopped)
        assertEquals(Session.Checking, viewModel.session)
        settle()
        assertEquals(listOf("revoke", "clear"), account.calls)
        assertEquals(Session.SignedOut, viewModel.session)
    }

    @Test
    fun `ログアウトの途中でアプリを閉じても、データを消す`() {
        val viewModel = launch()
        account.calls.clear()
        account.revoking = CompletableDeferred()
        viewModel.signOut()
        settle()
        activity.clear()
        account.revoking?.complete(Unit)
        settle()
        assertEquals(listOf("revoke", "clear"), account.calls)
    }

    @Test
    fun `使っている間に失効したら、アプリに戻ったときにログイン画面へ戻す`() {
        val viewModel = launch()
        val screen = viewModel.openScreen()
        account.calls.clear()
        account.agentsFailure = ApiException("unauthorized", status = 401)

        viewModel.loadAgents()
        settle()
        assertTrue(screen.stopped)
        assertEquals(listOf("agents", "clear"), account.calls)
        assertEquals(Session.SignedOut, viewModel.session)
    }

    @Test
    fun `別の人でログインすると、前の人のデータを消してから始める`() {
        val viewModel = launch()
        // 前の人の取り直しが返らないうちにログアウトする。
        val late = CompletableDeferred<Unit>()
        account.agentsGate = late
        viewModel.loadAgents()
        settle()
        viewModel.signOut()
        settle()
        account.agentsGate = null
        account.calls.clear()

        account.user = SessionUser("other", "別の人", "user")
        viewModel.signIn("other-token")
        late.completeExceptionally(ApiException("unauthorized", status = 401))
        settle()
        assertEquals(listOf("clear", "save other-token", "agents"), account.calls)
        assertEquals("other", viewModel.userId())
    }
}

private class FakeAccount : Account {
    /** 一覧の取得・片付けの順番。 */
    val calls = mutableListOf<String>()
    var token: String? = "token"
    var user: SessionUser? = SessionUser("suki", "すき", "user")

    /** すべての通信が失敗する。 */
    var failure: ApiException? = null
    var agentsFailure: ApiException? = null

    /** 終わるまで待たせる。 */
    var agentsGate: CompletableDeferred<Unit>? = null
    var revoking: CompletableDeferred<Unit>? = null

    override suspend fun hasToken() = token != null

    override suspend fun saveToken(token: String) {
        calls += "save $token"
        this.token = token
    }

    override suspend fun currentUser(): SessionUser? {
        failure?.let { throw it }
        return user
    }

    override suspend fun refreshAgents() {
        calls += "agents"
        (failure ?: agentsFailure)?.let { throw it }
        agentsGate?.await()
    }

    override suspend fun revoke() {
        calls += "revoke"
        revoking?.await()
    }

    override suspend fun clearUserData() {
        calls += "clear"
        token = null
    }
}
