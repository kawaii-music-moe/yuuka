package moe.kawaiimusic.agentdesk.data

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.serialization.Serializable

/** 切り替え先のエージェント（サーバーの Bot）。clients/pwa/src/api/agents.ts と同じ扱い。`discord_avatar_url` は Discord 連携のアイコン。 */
@Serializable
data class Agent(val id: String, val name: String, val discord_avatar_url: String? = null) {
    /** アイコンの URL（無ければ null）。 */
    val avatarUrl: String? get() = discord_avatar_url?.takeIf { it.isNotBlank() }
}

@Serializable
data class BotsResponse(val bots: List<Agent> = emptyList())

/**
 * システム Bot。Yuuka の使い方の案内役で個人データを持たないため扱わない
 * （切り替え候補に出さず、サーバーも `/api/client/...` で 403 にする）。
 */
const val SYSTEM_AGENT_ID = "system_default"

/** `/api/bots` の一覧（自分の Bot・共有された Bot・システム Bot）から、扱うエージェントだけを残す。 */
fun toAgents(bots: List<Agent>): List<Agent> = bots.filter { it.id != SYSTEM_AGENT_ID }

/** `/api/client/...` のパスに選択中エージェントの `botId` を付ける。 */
fun withAgent(path: String, agentId: String): String =
    "$path${if ('?' in path) '&' else '?'}botId=${java.net.URLEncoder.encode(agentId, "UTF-8")}"

/**
 * 選択中のエージェント。`/api/client/...` はすべてこの Bot のデータを読み書きする（サーバーは `botId` 必須）。
 * 選択は端末に保存し、一覧に無くなっていれば（未選択・削除・共有解除）先頭のエージェントを選ぶ。
 */
class AgentStore(context: Context) {
    private val prefs = context.getSharedPreferences("agent", Context.MODE_PRIVATE)

    var selectedId by mutableStateOf(prefs.getString(KEY_ID, null)?.takeIf { it != SYSTEM_AGENT_ID }.orEmpty())
        private set

    var agents by mutableStateOf<List<Agent>>(emptyList())
        private set

    /** 選択中のエージェント（一覧を取る前・未選択は null）。 */
    val selected: Agent? get() = agents.firstOrNull { it.id == selectedId }

    fun select(id: String) {
        selectedId = id
        prefs.edit().apply { if (id.isEmpty()) remove(KEY_ID) else putString(KEY_ID, id) }.apply()
    }

    /** 一覧を取り直す。失敗したときは直前の一覧と選択を残す（一時的な失敗で選択が消えないように）。 */
    suspend fun refresh(api: ApiClient): List<Agent> {
        val list = toAgents(api.get<BotsResponse>("/api/bots").bots)
        agents = list
        if (list.none { it.id == selectedId }) select(list.firstOrNull()?.id.orEmpty())
        return list
    }

    private companion object {
        const val KEY_ID = "id"
    }
}
