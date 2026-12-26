package moe.kawaiimusic.agentdesk.util

import moe.kawaiimusic.agentdesk.data.ChatMessage
import moe.kawaiimusic.agentdesk.data.ChatReplyTo

/** 引用に出す本文の最大文字数（サーバーの引用と同じ）。 */
private const val QUOTE_CHARS = 160

private val LINK = Regex("""!?\[([^\]]*)]\([^)]*\)""")
private val LINE_MARK = Regex("""^\s*(?:#{1,6}|>|[-*+]|\d+\.)\s+""", RegexOption.MULTILINE)
private val EMPHASIS = Regex("""\*\*|__|~~|`+""")
private val SPACES = Regex("""\s+""")

/** 発言を、返信先の引用（送信中の表示と入力欄の上）にする。絵文字などの途中では切らない。 */
fun quoteOf(message: ChatMessage): ChatReplyTo {
    val text = message.content
    val end = if (text.codePointCount(0, text.length) <= QUOTE_CHARS) text.length else text.offsetByCodePoints(0, QUOTE_CHARS)
    return ChatReplyTo(message.id, message.role, text.substring(0, end))
}

/** 引用の 1 行表示（PWA の `quoteText`）。Markdown の記号と改行を落とし、本文が無ければ添付とみなす。 */
fun quoteText(quote: ChatReplyTo): String = quote.content
    .replace(LINK, "$1")
    .replace(LINE_MARK, "")
    .replace(EMPHASIS, "")
    .replace(SPACES, " ")
    .trim()
    .ifEmpty { "[添付ファイル]" }

/** サーバーに保存済みの発言か（送信中の仮の発言には返信できない）。 */
fun canReplyTo(message: ChatMessage): Boolean = message.id.toLongOrNull() != null
