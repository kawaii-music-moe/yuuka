package moe.kawaiimusic.agentdesk.ui.screens

import moe.kawaiimusic.agentdesk.data.ApiException
import moe.kawaiimusic.agentdesk.data.ChatReplyTimeoutException

/** サーバーの案内文をそのまま出す、同期的な拒否（キー未設定 400 / 処理中 409 / レート制限 429）。 */
private val REJECT_STATUSES = setOf(400, 409, 429)

/**
 * 送信・応答待ちの失敗を、画面に出す案内文にする（clients/pwa/src/utils/chatReply.ts の describeChatError と同じ規則）。
 *
 * @param timeout 応答を待ちきれなかったときの案内文（どこで履歴を確かめるかが画面ごとに違う）。
 * @param detail ほかの失敗は例外のメッセージを出す（音声入力・読み上げの失敗をそのまま案内するため）。
 */
internal fun describeChatError(cause: Throwable, timeout: String, detail: Boolean = false): String = when {
    cause is ApiException && cause.serverMessage != null && cause.status in REJECT_STATUSES -> cause.serverMessage
    cause is ChatReplyTimeoutException -> timeout
    cause is ApiException && cause.status == 401 -> "ログインの有効期限が切れました。ログインし直してください。"
    detail && cause !is ApiException && !cause.message.isNullOrEmpty() -> cause.message!!
    else -> "メッセージを送信できませんでした。"
}
