package moe.kawaiimusic.agentdesk.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.NavType
import androidx.navigation.compose.NavHost
import androidx.navigation.compose.composable
import androidx.navigation.navArgument
import java.time.LocalDate
import moe.kawaiimusic.agentdesk.AppContainer
import moe.kawaiimusic.agentdesk.data.AgentStore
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
import moe.kawaiimusic.agentdesk.util.ChatReadStore
import moe.kawaiimusic.agentdesk.util.dayFromKey
import moe.kawaiimusic.agentdesk.voice.ChatReplySpeaker
import moe.kawaiimusic.agentdesk.voice.SpeechInput

/** 画面を開く。[date] はチャットのカードの日付（カレンダーはその日、家計はその月を開く）。 */
internal fun NavHostController.go(screen: Screen, fromChat: Boolean = false, date: LocalDate? = null) {
    if (fromChat) {
        // チャットの参照カードから開くときはチャットの上に積む（「チャットに戻る」で応答待ちごと戻れる）。
        navigate(screen.destination(fromChat = true, date = date)) { launchSingleTop = true }
        return
    }
    navigate(screen.destination(date = date)) {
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

internal fun NavHostController.backToChat() {
    if (Screen.fromRoute(previousBackStackEntry?.destination?.route) == Screen.Chat) popBackStack() else go(Screen.Chat)
}

/** 画面の切り替え（PWA の router）。 */
@Composable
internal fun AgentNavHost(
    nav: NavHostController,
    container: AppContainer,
    agents: AgentStore,
    resolveUrl: (String) -> String,
    alarmAddRequested: Boolean,
    onAlarmAddHandled: () -> Unit,
    onLoadAgents: () -> Unit,
    modifier: Modifier,
) {
    val context = LocalContext.current
    val navigate: (Screen) -> Unit = { nav.go(it) }
    DeviceLinkEffects(container, agents, onLoadAgents) { nav.go(it) }
    NavHost(nav, startDestination = Screen.Chat.pattern, modifier = modifier) {
        Screen.entries.forEach { screen ->
            composable(
                screen.pattern,
                arguments = listOf("from", "date").map { name -> navArgument(name) { type = NavType.StringType; nullable = true; defaultValue = null } },
            ) { entry ->
                val openedFromChat = entry.arguments?.getString("from") == "chat"
                val openedDate = dayFromKey(entry.arguments?.getString("date"))
                // エージェントを切り替えたら画面を作り直し、新しいエージェントのデータを読み直す（PWA と同じ）。
                val agentId = agents.selectedId
                key(agentId) {
                    val gateway = remember { container.gatewayFor(agentId) }
                    when (screen) {
                        Screen.Todo -> TodoScreen(gateway)
                        Screen.Calendar -> CalendarScreen(gateway, initialDate = openedDate)
                        Screen.Finance -> FinanceScreen(gateway, initialDate = openedDate)
                        Screen.Timeline -> TimelineScreen(gateway, resolveUrl, container.tokenStore::get)
                        // 保存したら開いた元へ戻る（設定・チャットの「共有ノート」から開いたときはその上に積んであるので戻るだけ）。
                        Screen.Notes -> NotesScreen(gateway, onSaved = { nav.backFromNotes() })
                        Screen.Archive -> ChatArchiveScreen(
                            gateway = gateway,
                            agent = agents.selected,
                            navigate = { target, date -> nav.go(target, fromChat = openedFromChat, date = date) },
                            resolveUrl = resolveUrl,
                            token = container.tokenStore::get,
                        )
                        Screen.Settings -> SettingsScreen(gateway, onOpenNotes = { nav.openNotesFromSettings() })
                        Screen.Alarm -> AlarmScreen(alarmAddRequested, onAlarmAddHandled)
                        Screen.Chat -> ChatScreen(
                            viewModel = viewModel(key = "chat-$agentId") {
                                ChatViewModel(
                                    agentId = agentId,
                                    gateway = gateway,
                                    resolver = context.contentResolver,
                                    speech = SpeechInput(context.applicationContext),
                                    readStore = ChatReadStore(context.applicationContext, agentId),
                                    replySpeaker = ChatReplySpeaker(context, gateway, container.api),
                                )
                            },
                            agent = agents.selected,
                            navigate = { target, fromChatRef, date -> nav.go(target, fromChatRef, date) },
                            resolveUrl = resolveUrl,
                            token = container.tokenStore::get,
                        )
                        Screen.Voice -> VoiceScreen(
                            viewModel = viewModel(key = "voice-$agentId") { VoiceViewModel(context, gateway, container.api) },
                            navigate = navigate,
                        )
                    }
                }
            }
        }
    }
}
