package moe.kawaiimusic.agentdesk.watch

// 返事を表示するたびに作り直さないよう、正規表現は一度だけ作る（適用順は displayText のとおり）。
private val CODE_BLOCK = Regex("```[\\s\\S]*?```")
private val IMAGE = Regex("!\\[[^\\]]*]\\([^)]*\\)")
private val LINK = Regex("\\[([^\\]]+)]\\([^)]*\\)")
private val HEADING = Regex("(?m)^[ \\t]{0,3}#{1,6}[ \\t]*")
private val BULLET = Regex("(?m)^[ \\t]*[-*+][ \\t]+")
private val INLINE_MARKS = Regex("(\\*\\*|__|`|~~)")
private val BLANK_LINES = Regex("\\n{3,}")

/** 時計の小さな画面向けに、Markdown の記号を落として読みやすくする（表示だけ。中身はスマホのチャットで読める）。 */
internal fun displayText(markdown: String): String = markdown
    .replace(CODE_BLOCK, "（コードはスマホで）")
    .replace(IMAGE, "")
    .replace(LINK, "$1")
    .replace(HEADING, "")
    .replace(BULLET, "・")
    .replace(INLINE_MARKS, "")
    .replace(BLANK_LINES, "\n\n")
    .trim()
