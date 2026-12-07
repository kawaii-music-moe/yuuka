package moe.kawaiimusic.agentdesk.device

import android.content.Context
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailabilityLight
import com.google.android.gms.tasks.Task
import com.google.firebase.FirebaseApp
import com.google.firebase.FirebaseOptions
import com.google.firebase.messaging.FirebaseMessaging
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import moe.kawaiimusic.agentdesk.AgentDeskApplication
import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.AppJson
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/**
 * FCM（Google Play 開発者サービス）への登録。
 *
 * アプリは常駐接続をせず、サーバーがイベントを積んだら FCM で起こしてもらう（[PushService]）。Firebase の設定値は
 * ビルドに焼き込まず、サーバー（`GET /api/client/device/push-config`）から受け取って端末に覚えておく。FCM で
 * 起こされたときはアプリの画面が無いので、[initFromCache] で覚えた値から Firebase を初期化する。
 *
 * [sync] は、設定がオンでログイン済みなら、この端末の FCM トークンと許可している機能をサーバーへ登録し、
 * 届いているイベントも読む（アプリを開いたときの取りこぼし防止）。オフなら登録を外す。
 */
object PushRegistration {
    enum class Status {
        /** 設定でオフ・ログインしていない。 */
        Off,
        Registering,
        Active,

        /** サーバーが FCM に対応していない（`FCM_*` が未設定）。 */
        ServerDisabled,

        /** Google Play 開発者サービスが使えない端末。 */
        Unavailable,
        Failed,
    }

    private val _status = MutableStateFlow(Status.Off)
    val status: StateFlow<Status> = _status.asStateFlow()

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val lock = Mutex()

    /** 覚えている設定値で Firebase を初期化する（Application.onCreate で呼ぶ）。 */
    fun initFromCache(context: Context) {
        loadOptions(context)?.let { ensureFirebase(context, it) }
    }

    /** 登録し直す（アプリを開いた・設定を変えた・FCM のトークンが変わった）。結果は [status]。 */
    fun refresh(context: Context) {
        val app = context.applicationContext
        scope.launch { sync(app) }
    }

    suspend fun sync(context: Context) = lock.withLock {
        val app = context.applicationContext
        val container = (app as AgentDeskApplication).container
        val settings = DeviceSettings(app)
        if (container.tokenStore.get() == null) {
            _status.value = Status.Off
            return@withLock
        }
        if (!settings.linkEnabled) {
            deleteOnServer(app)
            _status.value = Status.Off
            return@withLock
        }
        _status.value = Status.Registering
        _status.value = try {
            register(app, settings)
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            Status.Failed
        }
    }

    /** サーバーから登録を外す（ログアウトの前に呼ぶ）。失敗しても続ける。 */
    suspend fun unregister(context: Context) = lock.withLock {
        deleteOnServer(context.applicationContext)
        _status.value = Status.Off
    }

    private suspend fun register(app: Context, settings: DeviceSettings): Status {
        val container = (app as AgentDeskApplication).container
        val config = container.api.get<PushConfig>("/api/client/device/push-config")
        val options = config.toOptions() ?: run {
            saveOptions(app, null)
            return Status.ServerDisabled
        }
        if (GoogleApiAvailabilityLight.getInstance().isGooglePlayServicesAvailable(app) != ConnectionResult.SUCCESS) {
            return Status.Unavailable
        }
        saveOptions(app, config)
        ensureFirebase(app, options)
        val token = FirebaseMessaging.getInstance().token.awaitResult()
        // 初めてならカーソルを覚え、届いているイベントがあれば処理する（登録より前に積まれた分の取りこぼし防止）。
        DeviceEventProcessor(app).fetchAndHandle()
        container.api.request(
            "/api/client/device/push",
            { },
            method = "PUT",
            body = AppJson.encodeToString(PushRegistrationBody.serializer(), PushRegistrationBody(token, settings.capabilities())),
        )
        return Status.Active
    }

    private suspend fun deleteOnServer(app: Context) {
        val container = (app as AgentDeskApplication).container
        if (container.tokenStore.get() == null) return
        try {
            container.api.request("/api/client/device/push", { }, method = "DELETE")
        } catch (e: CancellationException) {
            throw e
        } catch (_: ApiException) {
            // 古いサーバー（404）・通信の失敗。サーバーは無効になったトークンを送信時に外す。
        } catch (_: Exception) {
        }
    }

    private fun ensureFirebase(context: Context, options: FirebaseOptions) {
        if (FirebaseApp.getApps(context).isNotEmpty()) return
        try {
            FirebaseApp.initializeApp(context, options)
        } catch (_: IllegalStateException) {
            // 別のスレッドが先に初期化した。
        }
    }

    private fun PushConfig.toOptions(): FirebaseOptions? {
        if (!enabled) return null
        val appId = applicationId?.takeIf { it.isNotBlank() } ?: return null
        val key = apiKey?.takeIf { it.isNotBlank() } ?: return null
        val project = projectId?.takeIf { it.isNotBlank() } ?: return null
        val sender = senderId?.takeIf { it.isNotBlank() } ?: return null
        return FirebaseOptions.Builder()
            .setApplicationId(appId)
            .setApiKey(key)
            .setProjectId(project)
            .setGcmSenderId(sender)
            .build()
    }

    private fun saveOptions(context: Context, config: PushConfig?) {
        prefs(context).edit().apply {
            if (config == null) remove(KEY_CONFIG) else putString(KEY_CONFIG, AppJson.encodeToString(PushConfig.serializer(), config))
        }.apply()
    }

    private fun loadOptions(context: Context): FirebaseOptions? = prefs(context).getString(KEY_CONFIG, null)?.let { raw ->
        runCatching { AppJson.decodeFromString(PushConfig.serializer(), raw) }.getOrNull()?.toOptions()
    }

    private fun prefs(context: Context) = context.applicationContext.getSharedPreferences("push", Context.MODE_PRIVATE)

    private const val KEY_CONFIG = "config"
}

private suspend fun <T> Task<T>.awaitResult(): T = suspendCancellableCoroutine { cont ->
    addOnCompleteListener { task ->
        if (task.isSuccessful) {
            cont.resume(task.result)
        } else {
            cont.resumeWithException(task.exception ?: IllegalStateException("Firebase の処理に失敗しました"))
        }
    }
}
