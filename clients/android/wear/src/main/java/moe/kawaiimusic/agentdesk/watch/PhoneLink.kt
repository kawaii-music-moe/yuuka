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
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.tasks.await
import moe.kawaiimusic.agentdesk.wear.CAPABILITY_PHONE
import java.util.concurrent.atomic.AtomicInteger

/** スマホのアプリ（[CAPABILITY_PHONE] を名乗る端末）へメッセージを送る。 */
object PhoneLink {
    /** 画面を閉じても送り終えられるよう、プロセスの間だけ生きるスコープ。 */
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    /** 前に見つけたスマホ。送るたびに探さないために覚えておき、つながり方が変わったら忘れる。 */
    @Volatile
    private var known: Node? = null

    /** スマホのつながり方が変わった回数。探している間に変わった結果を覚えないために使う。 */
    private val changes = AtomicInteger()
    private val onChanged = CapabilityClient.OnCapabilityChangedListener {
        changes.incrementAndGet()
        known = null
    }
    private val watchLock = Mutex()
    private var watching = false

    /** つながっているスマホ（直接つながっているものを優先）を探して覚える。見つからなければ null。 */
    private suspend fun findPhone(context: Context): Node? {
        val client = Wearable.getCapabilityClient(context.applicationContext)
        watchLock.withLock {
            if (!watching) {
                client.addListener(onChanged, CAPABILITY_PHONE).await()
                watching = true
            }
        }
        val before = changes.get()
        val nodes = client.getCapability(CAPABILITY_PHONE, CapabilityClient.FILTER_REACHABLE).await().nodes
        val node = nodes.firstOrNull { it.isNearby } ?: nodes.firstOrNull()
        if (changes.get() == before) known = node
        return node
    }

    private suspend fun sendTo(node: Node, context: Context, path: String, data: ByteArray) {
        Wearable.getMessageClient(context.applicationContext).sendMessage(node.id, path, data).await()
    }

    /** 覚えているスマホへ送る。覚えていない・受け付けられなかったら false（送られていないので探し直してよい）。 */
    private suspend fun sendToKnown(context: Context, path: String, data: ByteArray): Boolean {
        val node = known ?: return false
        return try {
            sendTo(node, context, path, data)
            true
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            known = null
            false
        }
    }

    /** 送れたら true（スマホが見つからない・届かないと false）。 */
    suspend fun send(context: Context, path: String, data: ByteArray = ByteArray(0)): Boolean = try {
        if (sendToKnown(context, path, data)) {
            true
        } else {
            val node = findPhone(context)
            if (node != null) sendTo(node, context, path, data)
            node != null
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
