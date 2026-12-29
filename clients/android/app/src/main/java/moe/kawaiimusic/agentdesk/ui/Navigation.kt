package moe.kawaiimusic.agentdesk.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.AccountBalanceWallet
import androidx.compose.material.icons.outlined.Alarm
import androidx.compose.material.icons.outlined.CalendarMonth
import androidx.compose.material.icons.outlined.Chat
import androidx.compose.material.icons.outlined.CheckCircle
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Timeline
import androidx.compose.ui.graphics.vector.ImageVector
import java.time.LocalDate

/** PWA のルート（clients/pwa/src/router.ts）と 1 対 1（ホームは置かず、`/` はチャット）。`path` は PWA の URL パス（参照カードの href 解決に使う）。 */
enum class Screen(val route: String, val path: String, val title: String) {
    Todo("todo", "/todo", "タスク"),
    Calendar("calendar", "/calendar", "カレンダー"),
    Finance("finance", "/finance", "家計"),
    // デイリータイムライン（その日の計画と記録）。管理画面から移した。
    Timeline("timeline", "/timeline", "デイリータイムライン"),
    // 共有ノート。メニューには出さず、設定とチャットの「共有ノート」から開く。
    Notes("notes", "/notes", "共有ノート"),
    Chat("chat", "/chat", "チャット"),
    // 端末のアラーム（Android アプリだけの画面。PWA には無い）。
    Alarm("alarm", "/alarm", "アラーム"),
    // 過去の会話（日付を選んで読むだけ）。チャット欄は毎日 0 時に空になるので、前の日の発言はここで読む。
    // ヘッダー右端のアーカイブのアイコンから開く（メニューには出さない）。
    Archive("chat-archive", "/chat/archive", "過去の会話"),
    // 音声で話す画面（読み上げ・ハンズフリー）。いい形が決まるまでメニューからは外しているが、処理は残してある。
    // 音声入力はチャットの入力欄のマイクに統合した（文字起こしして、そのままチャットとして送る）。
    Voice("voice", "/voice", "音声で話す"),
    Settings("settings", "/settings", "設定"),
    ;

    /**
     * NavHost に登録するパターン（`from=chat` で「チャットに戻る」を出す）。
     * `date`（`YYYY-MM-DD`）はチャットのカードの日付で、カレンダーはその日、家計はその月を開く（PWA の `?date=` と同じ）。
     */
    val pattern: String get() = "$route?from={from}&date={date}"

    fun destination(fromChat: Boolean = false, date: LocalDate? = null): String {
        val query = listOfNotNull("from=chat".takeIf { fromChat }, date?.let { "date=$it" })
        return if (query.isEmpty()) route else "$route?${query.joinToString("&")}"
    }

    companion object {
        fun fromRoute(route: String?): Screen? = entries.firstOrNull { route?.substringBefore('?') == it.route }

        /** 参照カードの `href`（`/todo?x=1#y` 等）から画面を解決する。 */
        fun fromHref(href: String): Screen? {
            val path = href.substringBefore('#').substringBefore('?').trimEnd('/').ifEmpty { "/" }
            if (path == "/") return Chat // PWA は `/` をチャットへ転送する
            return entries.firstOrNull { it.path == path }
        }
    }
}

/** サイドバー（PWA の `AppSidebar` と同じ項目・同じ順）。 */
data class MenuItem(val screen: Screen, val icon: ImageVector, val label: String)

@Suppress("DEPRECATION")
val MenuItems = listOf(
    MenuItem(Screen.Chat, Icons.Outlined.Chat, "チャット"),
    MenuItem(Screen.Todo, Icons.Outlined.CheckCircle, "タスク"),
    MenuItem(Screen.Calendar, Icons.Outlined.CalendarMonth, "予定"),
    MenuItem(Screen.Finance, Icons.Outlined.AccountBalanceWallet, "家計"),
    MenuItem(Screen.Timeline, Icons.Outlined.Timeline, "タイムライン"),
    MenuItem(Screen.Alarm, Icons.Outlined.Alarm, "アラーム"),
    MenuItem(Screen.Settings, Icons.Outlined.Settings, "設定"),
)
