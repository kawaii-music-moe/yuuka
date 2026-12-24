package moe.kawaiimusic.agentdesk.watch

import moe.kawaiimusic.agentdesk.wear.WatchAlarm
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WatchAlarmsTest {
    private val ringing = WatchAlarm(3, "07:00", "起床", true, 10)

    @Test
    fun clearsWhenTheRingingAlarmStops() {
        assertTrue(shouldClear(ringing, stoppedId = 3))
        assertFalse(shouldClear(ringing, stoppedId = 2))
    }

    /** 時計のアプリが終了すると、鳴っているアラームの記憶は無くなるが、通知は残っている。 */
    @Test
    fun clearsLeftoverNotificationAfterRestart() {
        assertTrue(shouldClear(ringing = null, stoppedId = 3))
    }
}
