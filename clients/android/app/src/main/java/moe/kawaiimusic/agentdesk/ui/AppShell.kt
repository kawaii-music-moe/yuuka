package moe.kawaiimusic.agentdesk.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Menu
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberDrawerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.AppContainer
import moe.kawaiimusic.agentdesk.data.SessionUser
import moe.kawaiimusic.agentdesk.ui.components.AgentAvatar
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.openInBrowser
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.attempt

/** PWA の `AppShell`（サイドバー + ヘッダー + 本体）。スマホと同じく、サイドバーは ☰ で開くドロワー。 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AppShell(container: AppContainer, user: SessionUser, onLogout: () -> Unit) {
    val nav = rememberNavController()
    val entry by nav.currentBackStackEntryAsState()
    val current = Screen.fromRoute(entry?.destination?.route) ?: Screen.Chat
    val fromChat = entry?.arguments?.getString("from") == "chat"
    val context = LocalContext.current
    // 送信中の自分の添付は端末のファイル（content://）のまま表示する。
    val resolveUrl: (String) -> String = { url ->
        if (url.startsWith("content:") || url.startsWith("file:")) url else container.api.resolve(url).toString()
    }
    val openAdmin = { openInBrowser(context, resolveUrl("/manage/")) }
    val agents = container.agentStore
    val drawerState = rememberDrawerState(DrawerValue.Closed)
    val scope = rememberCoroutineScope()
    // ヘッダーの＋でアラームの追加を開く合図（アラーム画面が受け取ったら false に戻す）。
    var alarmAddRequested by remember { mutableStateOf(false) }

    // 画面はすべて選択中のエージェント（自分の Bot・共有された Bot）のデータを扱う。一覧を取るまでは、前回選んで
    // いたエージェントがあればそのまま表示し、無ければ待つ。管理画面で Bot を作った・共有されたあとに戻ってきた
    // ときも候補に出るよう、アプリに戻るたびに取り直す。
    var agentsLoaded by remember { mutableStateOf(agents.agents.isNotEmpty()) }
    var agentsError by remember { mutableStateOf("") }
    fun loadAgents() {
        scope.launch {
            try {
                attempt(onFailure = { agentsError = "エージェントの一覧を取得できませんでした。" }) {
                    agents.refresh(container.api)
                    agentsError = ""
                }
            } finally {
                agentsLoaded = true
            }
        }
    }
    LifecycleResumeEffect(Unit) {
        loadAgents()
        onPauseOrDispose { }
    }

    fun closeDrawer() {
        scope.launch { drawerState.close() }
    }
    BackHandler(enabled = drawerState.isOpen) { closeDrawer() }

    ModalNavigationDrawer(
        drawerState = drawerState,
        drawerContent = {
            ModalDrawerSheet(drawerContainerColor = AgentColors.Surface1) {
                AppSidebar(
                    current = current,
                    user = user,
                    agents = agents,
                    onNavigate = {
                        nav.go(it)
                        closeDrawer()
                    },
                    onAgentChange = {
                        agents.select(it)
                        closeDrawer()
                    },
                    onAdmin = openAdmin,
                    onLogout = onLogout,
                )
            }
        },
    ) {
        Scaffold(
            containerColor = MaterialTheme.colorScheme.background,
            topBar = {
                TopAppBar(
                    colors = TopAppBarDefaults.topAppBarColors(containerColor = AgentColors.Surface1),
                    navigationIcon = {
                        IconButton(onClick = { scope.launch { drawerState.open() } }) {
                            Icon(Icons.Outlined.Menu, contentDescription = "メニューを開く")
                        }
                    },
                    title = {
                        // チャットでは「誰と話しているか」が分かるよう、見出しをエージェントのアイコンと名前にする（PWA と同じ）。
                        val chatAgent = agents.selected.takeIf { current == Screen.Chat }
                        if (chatAgent != null) {
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                                AgentAvatar(chatAgent.avatarUrl, size = 30.dp)
                                Text(chatAgent.name, fontSize = 16.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            }
                        } else {
                            Text(current.title, fontSize = 16.sp, fontWeight = FontWeight.Medium)
                        }
                    },
                    actions = {
                        if (current == Screen.Alarm) {
                            IconButton(onClick = { alarmAddRequested = true }) {
                                Icon(Icons.Outlined.Add, contentDescription = "アラームを追加")
                            }
                        }
                        if (current == Screen.Chat && agents.selectedId.isNotEmpty()) {
                            IconButton(onClick = { nav.go(Screen.Archive, fromChat = true) }) {
                                Icon(Icons.Outlined.Archive, contentDescription = "過去の会話")
                            }
                        }
                        if (fromChat) {
                            TextButton(onClick = { nav.backToChat() }) {
                                Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = null, modifier = Modifier.size(18.dp))
                                Text("チャットに戻る", modifier = Modifier.padding(start = 4.dp))
                            }
                        }
                    },
                )
            },
        ) { padding ->
            if (agents.selectedId.isEmpty()) {
                NoAgent(
                    loaded = agentsLoaded,
                    error = agentsError,
                    empty = agents.agents.isEmpty(),
                    onRetry = ::loadAgents,
                    onAdmin = openAdmin,
                    modifier = Modifier.padding(padding),
                )
            } else {
                AgentNavHost(
                    nav,
                    container,
                    agents,
                    resolveUrl,
                    alarmAddRequested = alarmAddRequested,
                    onAlarmAddHandled = { alarmAddRequested = false },
                    modifier = Modifier.padding(padding),
                )
            }
        }
    }
}

/** 使えるエージェントが無い・一覧を取れないとき。 */
@Composable
private fun NoAgent(loaded: Boolean, error: String, empty: Boolean, onRetry: () -> Unit, onAdmin: () -> Unit, modifier: Modifier) {
    Column(modifier.fillMaxSize().padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        PageState(loading = !loaded, error = error)
        if (error.isNotEmpty()) {
            OutlinedButton(onClick = onRetry) { Text("再試行") }
        } else if (loaded && empty) {
            Text("使えるエージェントがありません。管理画面で Bot を作成するか、共有してもらってください。", fontSize = 14.sp)
            TextButton(onClick = onAdmin) { Text("管理画面を開く") }
        }
    }
}
