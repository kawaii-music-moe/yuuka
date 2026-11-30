package moe.kawaiimusic.agentdesk.voice

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

// clients/pwa/src/voice/replyText.test.ts と同じ確認。
class ReplyTextTest {
    @Test
    fun dropsMarkdownSyntaxAndKeepsTheWords() {
        assertEquals(
            "今日の予定\n10時 定例\n資料 を確認",
            speakableText("## 今日の予定\n- **10時** 定例\n- [資料](https://example.com/a) を確認"),
        )
    }

    @Test
    fun replacesCodeBlocksTablesAndBareUrls() {
        assertTrue(speakableText("次を実行します。\n```bash\nls -la\n```").contains("コードは画面で確認してください"))
        assertTrue(speakableText("| 項目 | 金額 |\n|---|---|\n| 電気 | 5000 |").contains("表は画面で確認してください"))
        assertEquals("詳しくは リンク を見てください", speakableText("詳しくは https://example.com/x を見てください"))
    }

    @Test
    fun keepsOnlyTheEmojisTheTtsModelUnderstands() {
        assertEquals("できました😊", speakableText("できました😊🎉"))
        assertEquals("ふう😮‍💨", speakableText("ふう😮‍💨👨‍👩‍👧"))
    }

    @Test
    fun splitsOnSentenceEndingsAndMergesVeryShortPieces() {
        assertEquals(
            listOf("はい。今日は晴れです。", "明日は雨の予報なので傘を持っていってください。"),
            speechSentences("はい。今日は晴れです。明日は雨の予報なので傘を持っていってください。"),
        )
    }

    @Test
    fun keepsEverySentenceWithinTheLengthLimit() {
        val long = "あいうえおかきくけこ、".repeat(12) + "おわり。"
        speechSentences(long).forEach { assertTrue(it, it.codePointCount(0, it.length) <= MAX_SENTENCE_CHARS) }
    }

    @Test
    fun splitsALongFirstSentenceAtAComma() {
        val first = speechSentences("明日の午前十時から、本社の会議室で四半期の定例ミーティングがあります。").first()
        assertTrue(first.length <= FIRST_SENTENCE_CHARS)
        assertEquals("明日の午前十時から、", first)
    }

    @Test
    fun returnsNothingForAReplyWithoutSpeakableText() {
        assertEquals(emptyList<String>(), speechSentences("🎉🎉"))
    }
}
