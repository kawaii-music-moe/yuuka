package moe.kawaiimusic.agentdesk.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.Chat
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Home
import androidx.compose.ui.graphics.vector.ImageVector

/** PWA のルート（client/pwa/src/router.ts）と 1 対 1。`path` は PWA の URL パス（参照カードの href 解決に使う）。 */
enum class Screen(val route: String, val path: String, val title: String) {
    Home("home", "/", "ホーム"),
    Todo("todo", "/todo", "タスク"),
    Calendar("calendar", "/calendar", "カレンダー"),
    Finance("finance", "/finance", "家計"),
    Notes("notes", "/notes", "共有ノート"),
    Chat("chat", "/chat", "チャット"),
    Settings("settings", "/settings", "設定"),
    ;

    /** NavHost に登録するパターン（`from=chat` で「チャットへ戻る」を出す）。 */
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

/** 下部ナビゲーション（PWA の `BottomNavigation` と同じ 5 項目）。 */
data class BottomItem(val screen: Screen, val icon: ImageVector, val label: String)

@Suppress("DEPRECATION")
val BottomItems = listOf(
    BottomItem(Screen.Home, Icons.Outlined.Home, "ホーム"),
    BottomItem(Screen.Chat, Icons.Outlined.Chat, "チャット"),
    BottomItem(Screen.Todo, Icons.Outlined.CheckCircle, "タスク"),
    BottomItem(Screen.Calendar, Icons.Outlined.CalendarMonth, "予定"),
    BottomItem(Screen.Finance, Icons.Outlined.AccountBalanceWallet, "家計"),
)
