package moe.kawaiimusic.agentdesk.ui

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelStore
import androidx.lifecycle.ViewModelStoreOwner
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import moe.kawaiimusic.agentdesk.Account
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.SessionUser
import moe.kawaiimusic.agentdesk.ui.screens.PageLoad
import moe.kawaiimusic.agentdesk.util.attempt

internal sealed interface Session {
    /** 確かめている間と、ログアウトの片付けをしている間。 */
    data object Checking : Session
    data object Error : Session
    data object SignedOut : Session

    /**
     * ログイン中。画面の ViewModel（チャットの応答待ちなど）はここに置き、ログアウトしたらまとめて捨てる。Activity に
     * 置くと、ログアウトの後も動き続け、次にログインした人の画面にそのまま出てしまう。
     */
    class SignedIn(val user: SessionUser) : Session, ViewModelStoreOwner {
        override val viewModelStore = ViewModelStore()
    }
}

/**
 * ログインの状態（PWA の `App.vue`）。画面の作り直し（ダークモードの切り替えなど）では確かめ直さないよう、Activity より長く
 * 残る ViewModel に置く。プロセスが作り直されたら、保存したトークンから確かめ直す。
 */
internal class SessionViewModel(private val account: Account) : ViewModel() {
    var session by mutableStateOf<Session>(Session.Checking)
        private set

    /** エージェントの一覧の読み込み（使えるエージェントが無いときの案内に使う）。 */
    val agentsLoad = PageLoad()

    private var agentsJob: Job? = null

    init {
        check()
    }

    /** セッションを確かめる（起動時・再試行）。 */
    fun check() = startCheck { }

    /** 承認されたトークンでログインする。 */
    fun signIn(token: String) = startCheck {
        // 鍵の故障などで、前の人がログアウトを通らずにここへ来ることもある。
        account.clearUserData()
        account.saveToken(token)
    }

    private fun startCheck(prepare: suspend () -> Unit) {
        session = Session.Checking
        viewModelScope.launch {
            session = attempt(onFailure = { Session.Error }) {
                prepare()
                confirm()
            }
            // 一覧だけ取れなかったときは、画面を出してからもう一度取る。
            if (agentsLoad.error.isNotEmpty()) loadAgents()
        }
    }

    private suspend fun confirm(): Session {
        if (!account.hasToken()) return Session.SignedOut
        // `/api/client/...` は botId が要るので、一覧も画面を出す前に取る（待ち時間を増やさないよう同時に）。一覧が取れ
        // なくても、前回選んだエージェントで続ける。
        val user = coroutineScope {
            val current = async { account.currentUser() }
            agentsLoad.load(AGENTS_ERROR) { account.refreshAgents() }
            current.await()
        }
        if (user == null) {
            account.clearUserData()
            return Session.SignedOut
        }
        return Session.SignedIn(user)
    }

    /**
     * エージェントの一覧を取り直す。管理画面で Bot を作った・共有されたあとに戻ってきたときも候補に出るよう、アプリに
     * 戻るたびに呼ぶ（起動時は [check] が取っているので何もしない）。トークンが失効していたら、ここでログイン画面へ戻す。
     */
    fun loadAgents() {
        if (session !is Session.SignedIn) return
        agentsJob?.cancel()
        agentsJob = viewModelScope.launch {
            var expired = false
            agentsLoad.load(AGENTS_ERROR) {
                try {
                    account.refreshAgents()
                } catch (e: ApiException) {
                    expired = e.status == 401
                    throw e
                }
            }
            if (expired) endSession()
        }
    }

    fun signOut() = endSession { account.revoke() }

    /** ログイン中の状態を捨てる唯一の出口（ログアウト・トークンの失効）。[beforeClear] はトークンがまだ使える間に行う。 */
    private fun endSession(beforeClear: suspend () -> Unit = {}) {
        val signedIn = session as? Session.SignedIn ?: return
        session = Session.Checking
        // 取り直しの途中なら止める（後から 401 で返り、次にログインした人を追い出さないように）。
        agentsJob?.cancel()
        // データを消す前に、画面の処理（応答待ち・既読位置の保存など）を止める。
        signedIn.viewModelStore.clear()
        viewModelScope.launch {
            // 途中でアプリを閉じても、前の人のデータを残さない。
            withContext(NonCancellable) {
                beforeClear()
                account.clearUserData()
            }
            session = Session.SignedOut
        }
    }

    override fun onCleared() {
        (session as? Session.SignedIn)?.viewModelStore?.clear()
    }

    private companion object {
        const val AGENTS_ERROR = "エージェントの一覧を取得できませんでした。"
    }
}
