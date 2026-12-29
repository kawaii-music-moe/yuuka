package moe.kawaiimusic.agentdesk.ui

import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatReplyTimeoutException
import moe.kawaiimusic.agentdesk.ui.screens.ChatViewModel
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.time.LocalDate

class NavigationTest {
    @Test
    fun referenceHrefsResolveToScreens() {
        assertEquals(Screen.Todo, Screen.fromHref("/todo"))
        assertEquals(Screen.Calendar, Screen.fromHref("/calendar?month=2026-08#d15"))
        assertEquals(Screen.Chat, Screen.fromHref("/"))
        assertEquals(Screen.Notes, Screen.fromHref("/notes/"))
        assertNull(Screen.fromHref("/manage/"))
    }

    @Test
    fun routesRoundTrip() {
        Screen.entries.forEach { assertEquals(it, Screen.fromRoute(it.pattern)) }
    }

    @Test
    fun destinationsCarryChatAndCardDate() {
        assertEquals("calendar", Screen.Calendar.destination())
        assertEquals("calendar?from=chat", Screen.Calendar.destination(fromChat = true))
        assertEquals("finance?from=chat&date=2026-12-30", Screen.Finance.destination(fromChat = true, date = LocalDate.of(2026, 12, 30)))
        assertEquals(Screen.Finance, Screen.fromRoute(Screen.Finance.destination(fromChat = true, date = LocalDate.of(2026, 12, 30))))
    }

    @Test
    fun chatErrorsMatchPwaWording() {
        assertEquals("処理中です", ChatViewModel.describeError(ApiException("x", 409, "処理中です")))
        assertEquals("メッセージを送信できませんでした。", ChatViewModel.describeError(ApiException("x", 500, "boom")))
        assertEquals("ログインの有効期限が切れました。ログインし直してください。", ChatViewModel.describeError(ApiException("x", 401)))
        assertEquals(
            "エージェントの応答を待ちきれませんでした。しばらくしてから、画面を開き直して履歴を確認してください。",
            ChatViewModel.describeError(ChatReplyTimeoutException(1)),
        )
    }
}
