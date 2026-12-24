package moe.kawaiimusic.agentdesk.wear

import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class WatchChatWorkerTest {
    private fun input(text: String) = watchChatInput("a1b2c3d4", WatchChatRequest("r1", text, WatchChatMode.NOTIFY))

    @Test
    fun rejectsInstructionsTooLongForWorkManager() {
        assertNotNull(input("あ".repeat(3_000)))
        assertNull(input("あ".repeat(4_000)))
    }

    /** WorkManager は上限を超えると例外を投げる。文字の種類（バイト数や JSON での書き方が違う）によらず、渡す前に断る。 */
    @Test
    fun neverExceedsTheLimitWhateverTheCharacters() {
        for (char in listOf("a", "é", "あ", "😀", "\"", "\n", "\u0001")) {
            for (count in 0..12_000 step 100) input(char.repeat(count))
        }
    }
}
