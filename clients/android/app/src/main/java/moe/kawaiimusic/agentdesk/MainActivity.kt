package moe.kawaiimusic.agentdesk

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import moe.kawaiimusic.agentdesk.ui.AppRoot
import moe.kawaiimusic.agentdesk.ui.theme.AgentDeskTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val container = (application as AgentDeskApplication).container
        if (savedInstanceState == null) openFrom(intent)
        setContent {
            AgentDeskTheme {
                // Surface で既定の文字色（onBackground）を与える。Box のままだと Scaffold 外（ログイン等）の文字が黒になる。
                Surface(Modifier.fillMaxSize().imePadding(), color = MaterialTheme.colorScheme.background) {
                    AppRoot(container)
                }
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        openFrom(intent)
    }

    /** 通知などから開かれたとき、開く画面（とエージェント）を AppShell へ渡す。 */
    private fun openFrom(intent: Intent?) {
        val target = intent?.getStringExtra(EXTRA_OPEN) ?: return
        val container = (application as AgentDeskApplication).container
        container.openRequest = OpenRequest(target, intent.getStringExtra(EXTRA_AGENT_ID))
    }

    companion object {
        const val EXTRA_OPEN = "open"
        const val EXTRA_AGENT_ID = "agentId"
        const val OPEN_CHAT = "chat"
        const val OPEN_ALARMS = "alarms"
        const val OPEN_SETTINGS = "settings"
    }
}

/** 通知から開くときの行き先（[MainActivity.EXTRA_OPEN] の値と、チャットならエージェント）。 */
data class OpenRequest(val target: String, val agentId: String? = null)
