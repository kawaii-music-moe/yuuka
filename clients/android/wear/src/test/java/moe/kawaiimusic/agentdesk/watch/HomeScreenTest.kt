package moe.kawaiimusic.agentdesk.watch

import moe.kawaiimusic.agentdesk.wear.PhoneStatus
import org.junit.Assert.assertEquals
import org.junit.Test

class HomeScreenTest {
    private val ready = PhoneStatus(loggedIn = true, agentName = "ユウカ")

    @Test
    fun describesPhoneStatus() {
        assertEquals(PhoneSummary("ユウカ", canRetry = false), phoneSummary(ready, PhoneCheck.Asking))
        assertEquals(PhoneSummary("スマホが見つかりません", canRetry = true), phoneSummary(ready, PhoneCheck.Unreachable))
        assertEquals(PhoneSummary("スマホに確認しています…", canRetry = false), phoneSummary(null, PhoneCheck.Asking))
        assertEquals(
            PhoneSummary("スマホのアプリでログインしてください", canRetry = true),
            phoneSummary(PhoneStatus(loggedIn = false), PhoneCheck.Asking),
        )
        assertEquals(
            PhoneSummary("エージェントが選ばれていません", canRetry = true),
            phoneSummary(PhoneStatus(loggedIn = true), PhoneCheck.Asking),
        )
    }

    /** 返事が来ないまま、確認中の表示を続けない。 */
    @Test
    fun offersRetryWhenPhoneDoesNotAnswer() {
        assertEquals(PhoneSummary("スマホから返事がありません", canRetry = true), phoneSummary(null, PhoneCheck.TimedOut))
        // 待つ時間を過ぎてから届いた返事も、そのまま使う。
        assertEquals(PhoneSummary("ユウカ", canRetry = false), phoneSummary(ready, PhoneCheck.TimedOut))
    }

    @Test
    fun tellsUnknownAgentFromNoAgent() {
        val unknown = PhoneStatus(loggedIn = true, agentUnknown = true)
        assertEquals(PhoneSummary("エージェントを確認できませんでした", canRetry = true), phoneSummary(unknown, PhoneCheck.Asking))
    }
}
