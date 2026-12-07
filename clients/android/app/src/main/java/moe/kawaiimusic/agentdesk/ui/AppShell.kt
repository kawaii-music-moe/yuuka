package moe.kawaiimusic.agentdesk.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.clickable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Logout
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.AdminPanelSettings
import androidx.compose.material.icons.outlined.Archive
import androidx.compose.material.icons.outlined.Menu
import androidx.compose.material.icons.outlined.AccountCircle
import androidx.compose.material3.DrawerValue
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalDrawerSheet
import androidx.compose.material3.ModalNavigationDrawer
import androidx.compose.material3.NavigationDrawerItem
import androidx.compose.material3.NavigationDrawerItemDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberDrawerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import moe.kawaiimusic.agentdesk.AppContainer
import moe.kawaiimusic.agentdesk.R
import moe.kawaiimusic.agentdesk.data.AgentStore
import moe.kawaiimusic.agentdesk.data.SessionUser
import moe.kawaiimusic.agentdesk.ui.components.AgentAvatar
import moe.kawaiimusic.agentdesk.ui.components.AgentPicker
import moe.kawaiimusic.agentdesk.ui.components.PageState
import moe.kawaiimusic.agentdesk.ui.components.openInBrowser
import moe.kawaiimusic.agentdesk.ui.screens.AlarmScreen
import moe.kawaiimusic.agentdesk.ui.screens.CalendarScreen
import moe.kawaiimusic.agentdesk.ui.screens.ChatArchiveScreen
import moe.kawaiimusic.agentdesk.ui.screens.ChatScreen
import moe.kawaiimusic.agentdesk.ui.screens.ChatViewModel
import moe.kawaiimusic.agentdesk.ui.screens.FinanceScreen
import moe.kawaiimusic.agentdesk.ui.screens.NotesScreen
import moe.kawaiimusic.agentdesk.ui.screens.SettingsScreen
import moe.kawaiimusic.agentdesk.ui.screens.TimelineScreen
import moe.kawaiimusic.agentdesk.ui.screens.TodoScreen
import moe.kawaiimusic.agentdesk.ui.screens.VoiceScreen
import moe.kawaiimusic.agentdesk.ui.screens.VoiceViewModel
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors
import moe.kawaiimusic.agentdesk.util.ChatReadStore
import moe.kawaiimusic.agentdesk.voice.ChatReplySpeaker
import moe.kawaiimusic.agentdesk.voice.SpeechInput

private fun NavHostController.go(screen: Screen, fromChat: Boolean = false) {
    if (fromChat) {
        // チャットの参照カードから開くときはチャットの上に積む（「チャットに戻る」で応答待ちごと戻れる）。
        navigate(screen.destination(fromChat = true)) { launchSingleTop = true }
        return
    }
    navigate(screen.destination()) {
        // メニューからの移動は、各画面をスタックに積まず切り替える（戻るでチャットへ・状態は保存）。
        popUpTo(graph.findStartDestination().id) { saveState = true }
        launchSingleTop = true
        restoreState = true
    }
}

/** 設定から共有ノートを開く（設定の上に積み、保存・戻るで設定へ戻る）。 */
private fun NavHostController.openNotesFromSettings() {
    navigate(Screen.Notes.destination()) { launchSingleTop = true }
}

/** 共有ノートを保存したあと、開いた元（設定・チャット）へ戻る。 */
private fun NavHostController.backFromNotes() {
    if (Screen.fromRoute(previousBackStackEntry?.destination?.route) == Screen.Settings) popBackStack() else backToChat()
}

private fun NavHostController.backToChat() {
    if (Screen.fromRoute(previousBackStackEntry?.destination?.route) == Screen.Chat) popBackStack() else go(Screen.Chat)
}

/** PWA の `AppShell`（サイドバー + ヘッダー + 本体）。スマホと同じく、サイドバーは ☰ で開くドロワー。 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AppShell(container: AppContainer, user: SessionUser, onLogout: () -> Unit) {
    val nav = rememberNavController()
    val entry by nav.currentBackStackEntryAsState()
    val current = Screen.fromRoute(entry?.destination?.route) ?: Screen.Chat
    val fromChat = entry?.arguments?.getString("from") == "chat"
    val context = LocalContext.current
    val gateway = container.gateway
    // 送信中の自分の添付は端末のファイル（content://）のまま表示する。
    val resolveUrl: (String) -> String = { url ->
        if (url.startsWith("content:") || url.startsWith("file:")) url else container.api.resolve(url).toString()
    }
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
                agents.refresh(container.api)
                agentsError = ""
            } catch (e: CancellationException) {
                throw e
            } catch (_: Exception) {
                agentsError = "エージェントの一覧を取得できませんでした。"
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
                Sidebar(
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
                    onAdmin = { openInBrowser(context, resolveUrl("/manage/")) },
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
                    onAdmin = { openInBrowser(context, resolveUrl("/manage/")) },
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

/** 画面の切り替え（PWA の router）。 */
@Composable
private fun AgentNavHost(
    nav: NavHostController,
    container: AppContainer,
    agents: AgentStore,
    resolveUrl: (String) -> String,
    alarmAddRequested: Boolean,
    onAlarmAddHandled: () -> Unit,
    modifier: Modifier,
) {
    val context = LocalContext.current
    val gateway = container.gateway
    val navigate: (Screen) -> Unit = { nav.go(it) }
    DeviceLinkEffects(container, agents) { nav.go(it) }
    NavHost(nav, startDestination = Screen.Chat.pattern, modifier = modifier) {
        Screen.entries.forEach { screen ->
            composable(
                screen.pattern,
                arguments = listOf(navArgument("from") { type = NavType.StringType; nullable = true; defaultValue = null }),
            ) { entry ->
                val openedFromChat = entry.arguments?.getString("from") == "chat"
                // エージェントを切り替えたら画面を作り直し、新しいエージェントのデータを読み直す（PWA と同じ）。
                key(agents.selectedId) {
                    when (screen) {
                        Screen.Todo -> TodoScreen(gateway)
                        Screen.Calendar -> CalendarScreen(gateway)
                        Screen.Finance -> FinanceScreen(gateway)
                        Screen.Timeline -> TimelineScreen(gateway, resolveUrl, container.tokenStore::get)
                        // 保存したら開いた元へ戻る（設定・チャットの「共有ノート」から開いたときはその上に積んであるので戻るだけ）。
                        Screen.Notes -> NotesScreen(gateway, onSaved = { nav.backFromNotes() })
                        Screen.Archive -> ChatArchiveScreen(
                            gateway = gateway,
                            agent = agents.selected,
                            navigate = { target -> nav.go(target, fromChat = openedFromChat) },
                            resolveUrl = resolveUrl,
                            token = container.tokenStore::get,
                        )
                        Screen.Settings -> SettingsScreen(gateway, onOpenNotes = { nav.openNotesFromSettings() })
                        Screen.Alarm -> AlarmScreen(alarmAddRequested, onAlarmAddHandled)
                        Screen.Chat -> ChatScreen(
                            viewModel = viewModel(key = "chat-${agents.selectedId}") { ChatViewModel(gateway, context.contentResolver, SpeechInput(context.applicationContext), ChatReadStore(context.applicationContext, agents.selectedId), ChatReplySpeaker(context, gateway, container.api)) },
                            agent = agents.selected,
                            navigate = { target, fromChatRef -> nav.go(target, fromChatRef) },
                            resolveUrl = resolveUrl,
                            token = container.tokenStore::get,
                        )
                        Screen.Voice -> VoiceScreen(
                            viewModel = viewModel(key = "voice-${agents.selectedId}") { VoiceViewModel(context, gateway, container.api) },
                            navigate = navigate,
                        )
                    }
                }
            }
        }
    }
}

/** サイドバーの中身（PWA の `AppSidebar`）。 */
@Composable
private fun Sidebar(
    current: Screen,
    user: SessionUser,
    agents: AgentStore,
    onNavigate: (Screen) -> Unit,
    onAgentChange: (String) -> Unit,
    onAdmin: () -> Unit,
    onLogout: () -> Unit,
) {
    // メニューはスクロールし、アカウント欄は常に一番下に置く（PWA の `user-panel` と同じ）。
    Column(Modifier.fillMaxSize().padding(vertical = 12.dp)) {
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
            Row(
                Modifier.fillMaxWidth().clickable { onNavigate(Screen.Chat) }.padding(horizontal = 20.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                Image(painterResource(R.drawable.ic_yuuka), contentDescription = null, modifier = Modifier.size(28.dp).clip(RoundedCornerShape(8.dp)))
                Text("Yuuka", fontWeight = FontWeight.Bold, color = AgentColors.TextHigh, fontSize = 18.sp)
            }
            agents.selected?.let { selected ->
                AgentPicker(
                    agents.agents,
                    selected,
                    { onAgentChange(it.id) },
                    Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                )
            }
            MenuItems.forEach { item ->
                NavigationDrawerItem(
                    label = { Text(item.label) },
                    icon = { Icon(item.icon, contentDescription = null) },
                    selected = current == item.screen,
                    onClick = { onNavigate(item.screen) },
                    colors = NavigationDrawerItemDefaults.colors(
                        selectedContainerColor = AgentColors.PrimarySoft,
                        selectedIconColor = MaterialTheme.colorScheme.primary,
                        selectedTextColor = MaterialTheme.colorScheme.primary,
                        unselectedIconColor = AgentColors.TextMedium,
                        unselectedTextColor = AgentColors.TextHigh,
                    ),
                    modifier = Modifier.padding(horizontal = 12.dp),
                )
            }
        }
        HorizontalDivider(Modifier.padding(horizontal = 16.dp), color = AgentColors.Line)
        Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Outlined.AccountCircle, contentDescription = null, tint = AgentColors.TextMedium, modifier = Modifier.size(26.dp))
            Text(user.username, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f).padding(start = 8.dp))
            if (user.isAdmin) {
                IconButton(onClick = onAdmin) {
                    Icon(Icons.Outlined.AdminPanelSettings, contentDescription = "管理画面を開く", tint = MaterialTheme.colorScheme.primary)
                }
            }
            IconButton(onClick = onLogout) {
                Icon(Icons.AutoMirrored.Outlined.Logout, contentDescription = "ログアウト", tint = MaterialTheme.colorScheme.primary)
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
