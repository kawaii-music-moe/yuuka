package moe.kawaiimusic.agentdesk.watch

import android.content.Context
import com.google.android.gms.wearable.CapabilityClient
import com.google.android.gms.wearable.Node
import com.google.android.gms.wearable.Wearable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.tasks.await
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json

val WatchJson = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
    encodeDefaults = true
}

fun <T> encode(serializer: KSerializer<T>, value: T): ByteArray =
    WatchJson.encodeToString(serializer, value).toByteArray(Charsets.UTF_8)

fun <T> decode(serializer: KSerializer<T>, data: ByteArray): T? =
    runCatching { WatchJson.decodeFromString(serializer, String(data, Charsets.UTF_8)) }.getOrNull()

/** スマホのアプリ（[CAPABILITY_PHONE] を名乗る端末）へメッセージを送る。 */
object PhoneLink {
    /** 画面を閉じても送り終えられるよう、プロセスの間だけ生きるスコープ。 */
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** つながっているスマホ（直接つながっているものを優先）。見つからなければ null。 */
    private suspend fun phone(context: Context): Node? {
        val nodes = Wearable.getCapabilityClient(context.applicationContext)
            .getCapability(CAPABILITY_PHONE, CapabilityClient.FILTER_REACHABLE)
            .await()
            .nodes
        return nodes.firstOrNull { it.isNearby } ?: nodes.firstOrNull()
    }

    /** 送れたら true（スマホが見つからない・届かないと false）。 */
    suspend fun send(context: Context, path: String, data: ByteArray = ByteArray(0)): Boolean = try {
        val node = phone(context)
        if (node == null) {
            false
        } else {
            Wearable.getMessageClient(context.applicationContext).sendMessage(node.id, path, data).await()
            true
        }
    } catch (e: CancellationException) {
        throw e
    } catch (_: Exception) {
        false
    }

    /** 結果を待たずに送る（通知のボタンなど、すぐ戻る必要がある所から）。終わったら [done] を呼ぶ。 */
    fun sendDetached(context: Context, path: String, data: ByteArray, done: (Boolean) -> Unit = {}) {
        val app = context.applicationContext
        scope.launch { done(send(app, path, data)) }
    }
}
