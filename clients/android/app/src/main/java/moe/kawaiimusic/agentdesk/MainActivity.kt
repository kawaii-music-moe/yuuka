package moe.kawaiimusic.agentdesk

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
        setContent {
            AgentDeskTheme {
                // Surface で既定の文字色（onBackground）を与える。Box のままだと Scaffold 外（ログイン等）の文字が黒になる。
                Surface(Modifier.fillMaxSize().imePadding(), color = MaterialTheme.colorScheme.background) {
                    AppRoot(container)
                }
            }
        }
    }
}
