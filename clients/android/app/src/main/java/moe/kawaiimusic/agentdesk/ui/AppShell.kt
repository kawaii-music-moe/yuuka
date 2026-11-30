package moe.kawaiimusic.agentdesk.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.Logout
import androidx.compose.material.icons.outlined.AdminPanelSettings
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.SmartToy
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.navArgument
import moe.kawaiimusic.agentdesk.AppContainer
import moe.kawaiimusic.agentdesk.data.SessionUser
import moe.kawaiimusic.agentdesk.ui.components.openInBrowser
import moe.kawaiimusic.agentdesk.ui.screens.CalendarScreen
import moe.kawaiimusic.agentdesk.ui.screens.ChatScreen
import moe.kawaiimusic.agentdesk.ui.screens.ChatViewModel
import moe.kawaiimusic.agentdesk.ui.screens.DashboardScreen
import moe.kawaiimusic.agentdesk.ui.screens.FinanceScreen
import moe.kawaiimusic.agentdesk.ui.screens.NotesScreen
import moe.kawaiimusic.agentdesk.ui.screens.SettingsScreen
import moe.kawaiimusic.agentdesk.ui.screens.TodoScreen
import moe.kawaiimusic.agentdesk.ui.theme.AgentColors

private fun NavHostController.go(screen: Screen, fromChat: Boolean = false) {
    if (fromChat) {
        // チャットの参照カードから開くときはチャットの上に積む（「チャットへ戻る」で応答待ちごと戻れる）。
        navigate(screen.destination(fromChat = true)) { launchSingleTop = true }
        return
    }
    navigate(screen.destination()) {
        // 下部ナビと同じく、各画面はスタックに積まず切り替える（戻るでホームへ・状態は保存）。
        popUpTo(graph.findStartDestination().id) { saveState = true }
        launchSingleTop = true
        restoreState = true
    }
}

private fun NavHostController.backToChat() {
    if (Screen.fromRoute(previousBackStackEntry?.destination?.route) == Screen.Chat) popBackStack() else go(Screen.Chat)
}

/** PWA の `AppShell`（ヘッダー + 本体 + 下部ナビ）。 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AppShell(container: AppContainer, user: SessionUser, onLogout: () -> Unit) {
    val nav = rememberNavController()
    val entry by nav.currentBackStackEntryAsState()
    val current = Screen.fromRoute(entry?.destination?.route) ?: Screen.Home
    val fromChat = entry?.arguments?.getString("from") == "chat"
    val context = LocalContext.current
    val gateway = container.gateway
    val resolveUrl: (String) -> String = { container.api.resolve(it).toString() }
    val agents = container.agentStore

    Scaffold(
        containerColor = MaterialTheme.colorScheme.background,
        topBar = {
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(containerColor = AgentColors.Surface1),
                title = {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
                        Icon(
                            Icons.Outlined.SmartToy,
                            contentDescription = "Agent Desk",
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(23.dp).clickable { nav.go(Screen.Home) },
                        )
                        Text(current.title, fontSize = 16.sp, fontWeight = FontWeight.Medium)
                    }
                },
                actions = {
                    if (fromChat) {
                        IconButton(onClick = { nav.backToChat() }) {
                            Icon(Icons.AutoMirrored.Outlined.ArrowBack, contentDescription = "Back to chat", tint = MaterialTheme.colorScheme.primary)
                        }
                    }
                    if (user.isAdmin) {
                        IconButton(onClick = { openInBrowser(context, resolveUrl("/admin/")) }) {
                            Icon(Icons.Outlined.AdminPanelSettings, contentDescription = "Open administration", tint = MaterialTheme.colorScheme.primary)
                        }
                    }
                    IconButton(onClick = { nav.go(Screen.Settings) }) {
                        Icon(Icons.Outlined.Settings, contentDescription = "Open settings", tint = MaterialTheme.colorScheme.primary)
                    }
                    IconButton(onClick = onLogout) {
                        Icon(Icons.AutoMirrored.Outlined.Logout, contentDescription = "Log out", tint = MaterialTheme.colorScheme.primary)
                    }
                },
            )
        },
        bottomBar = {
            NavigationBar(containerColor = AgentColors.Surface1) {
                BottomItems.forEach { item ->
                    NavigationBarItem(
                        selected = current == item.screen,
                        onClick = { nav.go(item.screen) },
                        icon = { Icon(item.icon, contentDescription = null) },
                        label = { Text(item.label, fontSize = 10.sp) },
                        colors = NavigationBarItemDefaults.colors(
                            selectedIconColor = MaterialTheme.colorScheme.primary,
                            selectedTextColor = MaterialTheme.colorScheme.primary,
                            indicatorColor = AgentColors.PrimarySoft,
                            unselectedIconColor = AgentColors.TextMedium,
                            unselectedTextColor = AgentColors.TextMedium,
                        ),
                    )
                }
            }
        },
    ) { padding ->
        val navigate: (Screen) -> Unit = { nav.go(it) }
        NavHost(nav, startDestination = Screen.Home.pattern, modifier = Modifier.padding(padding)) {
            Screen.entries.forEach { screen ->
                composable(
                    screen.pattern,
                    arguments = listOf(navArgument("from") { type = NavType.StringType; nullable = true; defaultValue = null }),
                ) {
                    // エージェントを切り替えたら画面を作り直し、新しいエージェントのデータを読み直す（PWA と同じ）。
                    key(agents.selectedId) {
                        when (screen) {
                            Screen.Home -> DashboardScreen(gateway, navigate)
                            Screen.Todo -> TodoScreen(gateway)
                            Screen.Calendar -> CalendarScreen(gateway, navigate)
                            Screen.Finance -> FinanceScreen(gateway)
                            Screen.Notes -> NotesScreen(gateway)
                            Screen.Settings -> SettingsScreen(gateway, agents)
                            Screen.Chat -> ChatScreen(
                                viewModel = viewModel(key = "chat-${agents.selectedId}") { ChatViewModel(gateway) },
                                navigate = { target, fromChatRef -> nav.go(target, fromChatRef) },
                                resolveUrl = resolveUrl,
                                token = container.tokenStore::get,
                            )
                        }
                    }
                }
            }
        }
    }
}
