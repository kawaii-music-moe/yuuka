package moe.kawaiimusic.agentdesk

import android.content.Context
import coil.annotation.ExperimentalCoilApi
import coil.imageLoader
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import moe.kawaiimusic.agentdesk.data.HttpAgentGateway
import moe.kawaiimusic.agentdesk.data.SessionUser
import moe.kawaiimusic.agentdesk.data.revokeCurrentDevice
import moe.kawaiimusic.agentdesk.device.PushRegistration
import moe.kawaiimusic.agentdesk.util.ChatReadStore
import moe.kawaiimusic.agentdesk.util.cameraPhotoDir
import moe.kawaiimusic.agentdesk.util.ignoringFailure
import moe.kawaiimusic.agentdesk.util.legacyReceiptPhotoDir
import moe.kawaiimusic.agentdesk.voice.VoiceStore

/** ログイン中の人のトークンと、その人のデータ（`SessionViewModel` が使う。Keystore や FCM の無いテストでは差し替える）。 */
internal interface Account {
    suspend fun hasToken(): Boolean
    suspend fun saveToken(token: String)

    /** トークンの持ち主。失効していれば（401）null。 */
    suspend fun currentUser(): SessionUser?

    /** 切り替えられるエージェントを取り直す（選択が一覧に無ければ先頭を選ぶ）。 */
    suspend fun refreshAgents()

    /** サーバー側で、この端末への通知を外してトークンを失効させる。失敗しても続ける。 */
    suspend fun revoke()

    /**
     * この人のデータを端末から消す。ログイン中の人に属するものを端末に置くときは、ここで消す。
     * 端末の設定（通知・位置情報の共有・アラーム・カレンダーの表示・話す速さ）は残す。
     */
    suspend fun clearUserData()
}

internal class AppAccount(private val context: Context, private val container: AppContainer) : Account {
    // Keystore での暗号化・復号をメインスレッドで行わない。
    override suspend fun hasToken() = withContext(Dispatchers.IO) { container.tokenStore.get() != null }
    override suspend fun saveToken(token: String) = withContext(Dispatchers.IO) { container.tokenStore.set(token) }

    override suspend fun currentUser() = HttpAgentGateway(container.api).getCurrentUser()

    override suspend fun refreshAgents() = container.agentStore.refresh(container.api)

    override suspend fun revoke() {
        // FCM の登録はこの端末のトークンに付いているので、失効させる前に外す。
        PushRegistration.unregister(context)
        ignoringFailure { revokeCurrentDevice(container.api) }
    }

    @OptIn(ExperimentalCoilApi::class)
    override suspend fun clearUserData() {
        container.tokenStore.clear()
        container.agentStore.clear()
        container.openRequest = null
        ChatReadStore.clearAll(context)
        context.imageLoader.memoryCache?.clear()
        withContext(Dispatchers.IO) {
            ignoringFailure { context.imageLoader.diskCache?.clear() }
            cameraPhotoDir(context).deleteRecursively()
            legacyReceiptPhotoDir(context).deleteRecursively()
            VoiceStore.cacheDir(context).deleteRecursively()
        }
    }
}
