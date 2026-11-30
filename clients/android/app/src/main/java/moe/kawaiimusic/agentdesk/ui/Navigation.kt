package moe.kawaiimusic.agentdesk.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.Chat
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Description
import androidx.compose.material.icons.outlined.Home
import androidx.compose.material.icons.outlined.Mic
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.ui.graphics.vector.ImageVector

/** PWA のルート（clients/pwa/src/router.ts）と 1 対 1。`path` は PWA の URL パス（参照カードの href 解決に使う）。 */
enum class Screen(val route: String, val path: String, val title: String) {
    Home("home", "/", "ホーム"),
    Todo("todo", "/todo", "タスク"),
    Calendar("calendar", "/calendar", "カレンダー"),
    Finance("finance", "/finance", "家計"),
    Notes("notes", "/notes", "共有ノート"),
    Chat("chat", "/chat", "チャット"),
    Voice("voice", "/voice", "音声で話す"),
    Settings("settings", "/settings", "設定"),
    ;

    /** NavHost に登録するパターン（`from=chat` で「チャットに戻る」を出す）。 */
    val pattern: String get() = "$route?from={from}"

    fun destination(fromChat: Boolean = false): String = if (fromChat) "$route?from=chat" else route

    companion object {
        fun fromRoute(route: String?): Screen? = entries.firstOrNull { route?.substringBefore('?') == it.route }

        /** 参照カードの `href`（`/todo?x=1#y` 等）から画面を解決する。 */
        fun fromHref(href: String): Screen? {
            val path = href.substringBefore('#').substringBefore('?').trimEnd('/').ifEmpty { "/" }
            return entries.firstOrNull { it.path == path }
        }
    }
}

/** サイドバー（PWA の `AppSidebar` と同じ 8 項目・同じ順）。 */
data class MenuItem(val screen: Screen, val icon: ImageVector, val label: String)

@Suppress("DEPRECATION")
val MenuItems = listOf(
    MenuItem(Screen.Home, Icons.Outlined.Home, "ホーム"),
    MenuItem(Screen.Chat, Icons.Outlined.Chat, "チャット"),
    MenuItem(Screen.Voice, Icons.Outlined.Mic, "音声"),
    MenuItem(Screen.Todo, Icons.Outlined.CheckCircle, "タスク"),
    MenuItem(Screen.Calendar, Icons.Outlined.CalendarMonth, "予定"),
    MenuItem(Screen.Finance, Icons.Outlined.AccountBalanceWallet, "家計"),
    MenuItem(Screen.Notes, Icons.Outlined.Description, "共有ノート"),
    MenuItem(Screen.Settings, Icons.Outlined.Settings, "設定"),
)
