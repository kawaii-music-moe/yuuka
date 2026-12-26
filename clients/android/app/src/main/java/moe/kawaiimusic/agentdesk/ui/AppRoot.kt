package moe.kawaiimusic.agentdesk.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.viewmodel.compose.LocalViewModelStoreOwner
import androidx.lifecycle.viewmodel.compose.viewModel
import moe.kawaiimusic.agentdesk.AppAccount
import moe.kawaiimusic.agentdesk.AppContainer
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

/** PWA の `App.vue`：セッション確認 → 未ログインならログイン、確認失敗なら再試行、ログイン済みならシェル。 */
@Composable
fun AppRoot(container: AppContainer) {
    val context = LocalContext.current
    val viewModel = viewModel { SessionViewModel(AppAccount(context.applicationContext, container)) }
    LifecycleResumeEffect(viewModel) {
        viewModel.loadAgents()
        onPauseOrDispose { }
    }

    when (val session = viewModel.session) {
        Session.Checking -> Centered { Text("Loading…", color = AgentColors.TextMedium) }
        Session.Error -> Centered {
            Text("セッションを確認できませんでした。", color = AgentColors.TextMedium)
            OutlinedButton(onClick = { viewModel.check() }) { Text("再試行") }
        }
        Session.SignedOut -> LoginScreen(container.deviceAuth, onToken = viewModel::signIn)
        is Session.SignedIn -> CompositionLocalProvider(LocalViewModelStoreOwner provides session) {
            // Activity が保存した画面の状態（開いていた画面・入力の途中）を、別の人でログインしたときに復元しない。
            key(session.user.discordId) {
                AppShell(container, session.user, viewModel.agentsLoad, onLoadAgents = viewModel::loadAgents, onLogout = viewModel::signOut)
            }
        }
    }
}

@Composable
private fun Centered(content: @Composable () -> Unit) {
    Column(
        Modifier.fillMaxSize(),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
    ) { content() }
}
