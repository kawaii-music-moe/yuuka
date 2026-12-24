package moe.kawaiimusic.agentdesk

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import moe.kawaiimusic.agentdesk.data.AgentGateway
import moe.kawaiimusic.agentdesk.data.AgentStore
import moe.kawaiimusic.agentdesk.data.ApiClient
import moe.kawaiimusic.agentdesk.data.DeviceAuth
import moe.kawaiimusic.agentdesk.data.HttpAgentGateway
import moe.kawaiimusic.agentdesk.data.TokenStore

/**
 * アプリ全体で共有する依存（手動 DI）。
 *
 * @param serverUrl 接続先サーバー。ビルド時に焼き込んだ `BuildConfig.API_BASE` に固定する（ログイン画面で入力させない。
 * テストではモックサーバーの URL を渡す）。
 */
class AppContainer(context: Context, val serverUrl: String = BuildConfig.API_BASE.trimEnd('/')) {
    val tokenStore = TokenStore(context)

    val api = ApiClient(serverUrl, tokenProvider = tokenStore::get)

    /** 選択中のエージェント（Bot）。画面はこの Bot のデータを出す。 */
    val agentStore = AgentStore(context)
    val deviceAuth = DeviceAuth(api)

    /** 通知から開かれたときの行き先（AppShell が画面を切り替えたら null に戻す）。 */
    var openRequest by mutableStateOf<OpenRequest?>(null)

    /**
     * [agentId] の Bot のデータだけを読み書きする gateway。
     *
     * 選択中のエージェントは、画面や ViewModel が動いている途中でも変わる（メニュー・通知・一覧の取り直し）。呼ぶたびに
     * 選択を見ると、切り替える前に始めた応答待ちなどが切り替えた先の Bot へ向かうので、開いたときの Bot に固定して渡す。
     */
    fun gatewayFor(agentId: String): AgentGateway = HttpAgentGateway(api) { agentId }

    init {
        // 以前はログイン画面で接続先を入力して端末に保存していた。固定の接続先と違うサーバーのトークンは使えないので捨てる。
        val legacy = context.getSharedPreferences("server", Context.MODE_PRIVATE)
        legacy.getString("url", null)?.let { saved ->
            if (saved.trimEnd('/') != serverUrl) tokenStore.clear()
            legacy.edit().clear().apply()
        }
    }
}

/** アプリ全体で共有する依存（画面の無いサービス・ワーカー・受信処理からも使う）。 */
val Context.appContainer: AppContainer get() = (applicationContext as AgentDeskApplication).container
