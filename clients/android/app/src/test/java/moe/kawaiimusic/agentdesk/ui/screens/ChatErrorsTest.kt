package moe.kawaiimusic.agentdesk.ui.screens

import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatReplyTimeoutException
import org.junit.Assert.assertEquals
import org.junit.Test

class ChatErrorsTest {
    @Test
    fun `同期的な拒否はサーバーの案内文を、それ以外の失敗応答は決まった文を出す`() {
        listOf(400, 409, 429).forEach { status ->
            assertEquals("処理中です", describeChatError(ApiException("x", status, "処理中です"), timeout = "t"))
        }
        assertEquals("メッセージを送信できませんでした。", describeChatError(ApiException("x", 400), timeout = "t"))
        assertEquals("メッセージを送信できませんでした。", describeChatError(ApiException("x", 500, "boom"), timeout = "t"))
        assertEquals("ログインの有効期限が切れました。ログインし直してください。", describeChatError(ApiException("x", 401), timeout = "t"))
    }

    @Test
    fun `待ちきれないときは画面ごとの案内文を出す`() {
        assertEquals("t", describeChatError(ChatReplyTimeoutException(1), timeout = "t", detail = true))
        assertEquals(
            "エージェントの応答を待ちきれませんでした。チャット画面で履歴を確認してください。",
            describeVoiceError(ChatReplyTimeoutException(1)),
        )
    }

    @Test
    fun `例外のメッセージを出すのは detail のときだけで、通信の失敗では出さない`() {
        val microphone = IllegalStateException("マイクを使えません。")
        assertEquals("マイクを使えません。", describeVoiceError(microphone))
        assertEquals("メッセージを送信できませんでした。", describeChatError(microphone, timeout = "t"))
        assertEquals("メッセージを送信できませんでした。", describeVoiceError(IllegalStateException()))
        assertEquals("メッセージを送信できませんでした。", describeVoiceError(ApiException("Network error: x")))
    }
}
