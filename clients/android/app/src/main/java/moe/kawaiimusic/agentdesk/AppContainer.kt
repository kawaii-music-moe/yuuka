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

/** アプリ全体で共有する依存（手動 DI）。 */
class AppContainer(context: Context) {
    private val serverPrefs = context.getSharedPreferences("server", Context.MODE_PRIVATE)
    val tokenStore = TokenStore(context)

    /**
     * 接続先サーバー。既定はビルド時に焼き込んだ `BuildConfig.API_BASE`（サーバーから配布する APK では空のことがある）。
     * ログイン画面で変更でき、変更内容は端末に保存する。
     */
    var serverUrl: String = serverPrefs.getString(KEY_URL, null) ?: BuildConfig.API_BASE
        private set

    val api = ApiClient(serverUrl.ifBlank { "http://localhost" }, tokenProvider = tokenStore::get)

    /** 選択中のエージェント（Bot）。`/api/client/...` はすべてこの Bot のデータを読み書きする。 */
    val agentStore = AgentStore(context)
    val gateway: AgentGateway = HttpAgentGateway(api) { agentStore.selectedId }
    val deviceAuth = DeviceAuth(api)

    /** 通知から開かれたときの行き先（AppShell が画面を切り替えたら null に戻す）。 */
    var openRequest by mutableStateOf<OpenRequest?>(null)

    /** 接続先を変更する。不正な URL は [IllegalArgumentException]。サーバーが変わったらトークンは破棄する。 */
    fun updateServer(url: String) {
        val normalized = ApiClient.parseBase(url).toString().trimEnd('/')
        if (normalized != serverUrl) tokenStore.clear()
        api.setBase(normalized)
        serverUrl = normalized
        serverPrefs.edit().putString(KEY_URL, normalized).apply()
    }

    private companion object {
        const val KEY_URL = "url"
    }
}
