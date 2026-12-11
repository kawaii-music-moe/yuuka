package moe.kawaiimusic.agentdesk.voice

/*
 * エージェントの返答（Markdown）を、読み上げ用の文の列に変える（clients/pwa/src/voice/replyText.ts と同じ規則）。
 *
 * - コードブロック・表・URL は読み上げず、画面を見てもらう一言に置き換える。
 * - 絵文字は Irodori-TTS が演出として解釈するもの（ANNOTATION_EMOJIS）だけ残す。
 * - 文は句点などで区切る。最初の文は短く切って、最初の音を早く出す（長い文ほど生成に時間がかかる）。
 */

/** 長さ予測が理解する演出用の絵文字（clients/pwa/src/voice/tts/text.ts の ANNOTATION_EMOJIS と同じ）。 */
val ANNOTATION_EMOJIS = setOf(
    "⏩", "⏱️", "⏸️", "🌬️", "🍭", "🎛️", "🎭", "🎵", "🐢", "🐱", "👂", "👃", "👅", "👌", "👏", "💋", "💥", "💦", "💪",
    "📄", "📞", "📢", "📣", "😆", "😊", "😌", "😎", "😏", "😒", "😖", "😟", "😠", "😪", "😭", "😮", "😮‍💨", "😰", "😱",
    "😲", "😴", "🙄", "🙏", "🤐", "🤔", "🤢", "🤧", "🤭", "🥤", "🥱", "🥴", "🥵", "🥹", "🥺", "🫣", "🫶", "📖",
)

/** 1 文の上限（文字）。超えたら読点で分ける（長すぎる文は長さ予測と生成が不安定になる）。 */
const val MAX_SENTENCE_CHARS = 80

/** 最初の文の上限。最初の音が鳴るまでの時間を短くする。 */
const val FIRST_SENTENCE_CHARS = 24

/** これより短い文は次の文とつなげる（短すぎると 1 文ごとの固定時間が目立つ）。 */
private const val MIN_SENTENCE_CHARS = 6

private const val ZWJ = 0x200D
private const val VS16 = 0xFE0F

/** 絵文字（Extended_Pictographic 相当）か。JVM と古い Android の正規表現が対応していないため範囲で判定する。 */
private fun isPictographic(cp: Int): Boolean =
    cp in 0x1F000..0x1FAFF || cp in 0x2600..0x27BF || cp in 0x2300..0x23FF || cp in 0x2B00..0x2BFF ||
        cp in 0x1FC00..0x1FFFD || cp == 0x00A9 || cp == 0x00AE || cp == 0x203C || cp == 0x2049 ||
        cp in 0x2190..0x21FF || cp in 0x25A0..0x25FF || cp == 0x3030 || cp == 0x303D || cp == 0x3297 || cp == 0x3299

/** 演出として解釈される絵文字だけ残し、ほかの絵文字（ZWJ でつないだ並びごと）を消す。 */
private fun filterEmojis(text: String): String {
    val out = StringBuilder()
    var i = 0
    while (i < text.length) {
        val cp = text.codePointAt(i)
        if (!isPictographic(cp)) {
            out.appendCodePoint(cp)
            i += Character.charCount(cp)
            continue
        }
        // 絵文字 + 異体字セレクタ +（ZWJ + 絵文字 + 異体字セレクタ）* を 1 つのまとまりとして扱う。
        val start = i
        i += Character.charCount(cp)
        if (i < text.length && text.codePointAt(i) == VS16) i += 1
        while (i < text.length && text.codePointAt(i) == ZWJ) {
            val next = i + 1
            if (next >= text.length || !isPictographic(text.codePointAt(next))) break
            i = next + Character.charCount(text.codePointAt(next))
            if (i < text.length && text.codePointAt(i) == VS16) i += 1
        }
        val emoji = text.substring(start, i)
        if (emoji in ANNOTATION_EMOJIS) out.append(emoji)
    }
    return out.toString()
}

private fun String.cpLength(): Int = codePointCount(0, length)

/** 先頭から `count` 文字（コードポイント）。 */
private fun String.cpTake(count: Int): String = if (cpLength() <= count) this else substring(0, offsetByCodePoints(0, count))

private val REPLACEMENTS: List<Pair<Regex, String>> = listOf(
    Regex("```[\\s\\S]*?(```|$)") to "\n（コードは画面で確認してください）\n",
    Regex("(?m)(^\\|.*\\|\\s*$\\n?)+") to "\n（表は画面で確認してください）\n",
    Regex("!\\[[^\\]]*]\\([^)]*\\)") to "",
    Regex("\\[([^\\]]+)]\\((?:[^)]*)\\)") to "$1",
    Regex("<https?://[^>]+>|https?://[^\\s)）」』]+") to "リンク",
    Regex("<[^>]+>") to "",
    Regex("`([^`]*)`") to "$1",
    Regex("(?m)^\\s{0,3}#{1,6}\\s+") to "",
    Regex("(?m)^\\s*>\\s?") to "",
    Regex("(?m)^\\s*(?:[-*+]|\\d+[.)])\\s+(?:\\[[ xX]]\\s+)?") to "",
    Regex("(?m)^\\s*(?:-{3,}|\\*{3,}|_{3,})\\s*$") to "",
    Regex("(\\*\\*|__|\\*|_|~~)(?=\\S)([\\s\\S]*?\\S)\\1") to "$2",
)

// 返答のたびに使うので、正規表現は一度だけコンパイルしておく。
private val CRLF = Regex("\\r\\n?")
private val SPACES = Regex("[ \\t]+")
private val BLANK_LINES = Regex("\\n{2,}")

/** 文の区切り（句点などの直後）。 */
private val SENTENCE_END = Regex("(?<=[。．！？!?♪…\\n])")

/** Markdown の記法を外して、読み上げる平文にする。 */
fun speakableText(markdown: String): String {
    var text = markdown.replace(CRLF, "\n")
    for ((pattern, replacement) in REPLACEMENTS) text = pattern.replace(text, replacement)
    text = filterEmojis(text)
    return text.replace(SPACES, " ").replace(BLANK_LINES, "\n").trim()
}

private val COMMAS = listOf("、", "，", ",")

private fun lastComma(head: String): Int = COMMAS.maxOf { head.lastIndexOf(it) }

/** 長い文を読点（なければ空白）の位置で、上限を超えない範囲でなるべく後ろで分ける。 */
private fun splitLong(sentence: String, max: Int): List<String> {
    val out = mutableListOf<String>()
    var rest = sentence
    while (rest.cpLength() > max) {
        val head = rest.cpTake(max)
        var cut = lastComma(head)
        if (cut < max / 3) cut = head.lastIndexOf(" ")
        val at = if (cut >= max / 3) cut + 1 else head.length
        out += rest.substring(0, at).trim()
        rest = rest.substring(at).trim()
    }
    if (rest.isNotEmpty()) out += rest
    return out
}

/** 最初の文が長ければ、先頭の読点で 1 回だけ分ける（読点が無ければそのまま）。 */
private fun splitFirst(sentence: String): List<String> {
    if (sentence.cpLength() <= FIRST_SENTENCE_CHARS) return listOf(sentence)
    val head = sentence.cpTake(FIRST_SENTENCE_CHARS)
    val cut = lastComma(head)
    if (cut < MIN_SENTENCE_CHARS) return listOf(sentence)
    return listOf(sentence.substring(0, cut + 1).trim(), sentence.substring(cut + 1).trim()).filter { it.isNotEmpty() }
}

/** 読み上げる文の列。空なら読み上げるものが無い。 */
fun speechSentences(markdown: String): List<String> {
    val raw = speakableText(markdown)
        .split(SENTENCE_END)
        .map { it.replace("\n", " ").trim() }
        .filter { it.isNotEmpty() }
    val merged = mutableListOf<String>()
    for (sentence in raw) {
        val last = merged.lastOrNull()
        if (last != null && last.cpLength() < MIN_SENTENCE_CHARS && last.cpLength() + sentence.cpLength() <= MAX_SENTENCE_CHARS) {
            merged[merged.lastIndex] = last + sentence
        } else {
            merged += sentence
        }
    }
    val sentences = merged.flatMap { splitLong(it, MAX_SENTENCE_CHARS) }.toMutableList()
    if (sentences.isNotEmpty()) {
        val first = splitFirst(sentences.removeAt(0))
        sentences.addAll(0, first)
    }
    return sentences
}
