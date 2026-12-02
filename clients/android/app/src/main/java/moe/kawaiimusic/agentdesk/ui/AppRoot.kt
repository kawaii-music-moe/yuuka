package moe.kawaiimusic.agentdesk.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.AppContainer
import moe.kawaiimusic.agentdesk.data.SessionUser
import moe.kawaiimusic.agentdesk.data.revokeCurrentDevice
import moe.kawaiimusic.agentdesk.device.DeviceLinkService
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

private sealed interface Session {
    data object Checking : Session
    data object Error : Session
    data object SignedOut : Session
    data class SignedIn(val user: SessionUser) : Session
}

/** PWA の `App.vue`：セッション確認 → 未ログインならログイン、確認失敗なら再試行、ログイン済みならシェル。 */
@Composable
fun AppRoot(container: AppContainer) {
    var session by remember { mutableStateOf<Session>(if (container.tokenStore.get() == null) Session.SignedOut else Session.Checking) }
    var attempt by remember { mutableIntStateOf(0) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current

    LaunchedEffect(attempt) {
        if (session != Session.Checking) return@LaunchedEffect
        session = try {
            // `getCurrentUser` は 401 のみ null に丸める。それ以外の失敗は再試行を出す（PWA issue #47 と同じ扱い）。
            val user = container.gateway.getCurrentUser()
            if (user == null) {
                container.tokenStore.clear()
                Session.SignedOut
            } else {
                // 切り替えられるエージェントを取り直す（選択が一覧に無ければ先頭を選ぶ）。`/api/client/...` は botId 必須なので
                // 画面を出す前に済ませる。失敗しても直前の選択で続ける。
                try {
                    container.agentStore.refresh(container.api)
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                }
                Session.SignedIn(user)
            }
        } catch (e: CancellationException) {
            throw e
        } catch (_: Exception) {
            Session.Error
        }
    }

    when (val s = session) {
        Session.Checking -> Centered { Text("Loading…", color = AgentColors.TextMedium) }
        Session.Error -> Centered {
            Text("セッションを確認できませんでした。", color = AgentColors.TextMedium)
            OutlinedButton(onClick = {
                session = Session.Checking
                attempt++
            }) { Text("再試行") }
        }
        Session.SignedOut -> LoginScreen(container.deviceAuth, container.serverUrl, container::updateServer) { token ->
            container.tokenStore.set(token)
            session = Session.Checking
            attempt++
        }
        is Session.SignedIn -> AppShell(container, s.user) {
            // 常駐接続はこの端末のトークンで動くので、ログアウトしたら止める。
            DeviceLinkService.stop(context)
            scope.launch {
                // サーバー側でこの端末のトークンを失効させる。既に切れていてもログイン画面へは戻す。
                try {
                    revokeCurrentDevice(container.api)
                } catch (e: CancellationException) {
                    throw e
                } catch (_: Exception) {
                }
                container.tokenStore.clear()
                session = Session.SignedOut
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
