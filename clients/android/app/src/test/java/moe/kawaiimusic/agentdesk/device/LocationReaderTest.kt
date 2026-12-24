package moe.kawaiimusic.agentdesk.device

import android.location.LocationManager.GPS_PROVIDER
import android.location.LocationManager.NETWORK_PROVIDER
import org.junit.Assert.assertEquals
import org.junit.Test

class LocationReaderTest {
    @Test
    fun leavesTimeForNetworkAndAddress() {
        assertEquals(8_000L, measureWaitMs(15_000, rest = listOf(GPS_PROVIDER, NETWORK_PROVIDER)))
        assertEquals(12_000L, measureWaitMs(15_000, rest = emptyList()))
    }

    /** 測り方を順に使い切っても、残り時間を超えない（超えると FCM の処理ごと打ち切られる）。 */
    @Test
    fun allProvidersFitInTheRemainingTime() {
        val providers = listOf("fused", GPS_PROVIDER, NETWORK_PROVIDER)
        for (budget in listOf(16_000L, 6_000L, 1_000L, -500L)) {
            var remaining = budget
            providers.forEachIndexed { index, _ -> remaining -= measureWaitMs(remaining, providers.drop(index + 1)) }
            assertEquals(minOf(budget, 3_000L), remaining)
        }
    }
}
