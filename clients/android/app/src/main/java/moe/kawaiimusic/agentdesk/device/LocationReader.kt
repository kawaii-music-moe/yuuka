package moe.kawaiimusic.agentdesk.device

import android.annotation.SuppressLint
import android.content.Context
import android.location.Address
import android.location.Geocoder
import android.location.Location
import android.location.LocationManager
import android.os.Build
import android.os.CancellationSignal
import android.os.SystemClock
import androidx.core.content.ContextCompat
import androidx.core.location.LocationManagerCompat
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.time.Instant
import java.time.ZoneId
import java.util.Locale
import kotlin.coroutines.resume

/**
 * 端末の現在地を 1 回だけ測る（Google Play 開発者サービスに頼らず、端末の LocationManager を使う）。
 *
 * 測位できなければ、新しめ（[MAX_LAST_KNOWN_AGE_MS] 以内）の最後の位置を `stale: true` で返す。
 * 位置はサーバーへコマンドの結果として返すだけで、端末にもサーバーにも保存しない。
 */
class LocationReader(context: Context) {
    private val app = context.applicationContext
    private val manager = app.getSystemService(LocationManager::class.java)

    /**
     * 現在地。[deadline]（`SystemClock.elapsedRealtime` の時刻）までに返す。
     * 権限が無い・位置情報がオフ・測れないときは [CommandException]。
     */
    @SuppressLint("MissingPermission") // 呼び出し前に DeviceSettings.locationPermitted() を確かめる。
    suspend fun read(deadline: Long): JsonObject {
        val lm = manager ?: throw CommandException("この端末では位置情報を使えません。")
        if (!LocationManagerCompat.isLocationEnabled(lm)) {
            throw CommandException("端末の位置情報がオフになっています。")
        }
        val providers = preferredProviders(lm)
        var fix: Location? = null
        for ((index, provider) in providers.withIndex()) {
            fix = current(lm, provider, measureWaitMs(deadline - SystemClock.elapsedRealtime(), rest = providers.drop(index + 1)))
            if (fix != null) break
        }
        var stale = false
        if (fix == null) {
            fix = lm.getProviders(true)
                .mapNotNull { runCatching { lm.getLastKnownLocation(it) }.getOrNull() }
                .filter { System.currentTimeMillis() - it.time <= MAX_LAST_KNOWN_AGE_MS }
                .maxByOrNull { it.time }
            stale = true
        }
        val location = fix ?: throw CommandException("現在地を測れませんでした（屋内や電波の弱い場所かもしれません）。")
        val address = address(location, minOf(ADDRESS_WAIT_MS, deadline - SystemClock.elapsedRealtime()))
        return buildJsonObject {
            put("latitude", location.latitude)
            put("longitude", location.longitude)
            if (location.hasAccuracy()) put("accuracyMeters", location.accuracy.toDouble())
            if (location.hasAltitude()) put("altitudeMeters", location.altitude)
            put("capturedAt", Instant.ofEpochMilli(location.time).atZone(ZoneId.systemDefault()).toOffsetDateTime().toString())
            put("ageSeconds", ((System.currentTimeMillis() - location.time) / 1000).coerceAtLeast(0))
            put("stale", stale)
            if (address != null) put("address", address)
            put("mapsUrl", "https://www.openstreetmap.org/?mlat=${location.latitude}&mlon=${location.longitude}#map=17/${location.latitude}/${location.longitude}")
        }
    }

    private fun preferredProviders(lm: LocationManager): List<String> {
        val enabled = lm.getProviders(true)
        val order = buildList {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) add(LocationManager.FUSED_PROVIDER)
            add(LocationManager.GPS_PROVIDER)
            add(LocationManager.NETWORK_PROVIDER)
        }
        return order.filter { it in enabled }
    }

    @SuppressLint("MissingPermission")
    private suspend fun current(lm: LocationManager, provider: String, timeoutMs: Long): Location? = withTimeoutOrNull(timeoutMs) {
        suspendCancellableCoroutine { cont ->
            val signal = CancellationSignal()
            cont.invokeOnCancellation { signal.cancel() }
            try {
                LocationManagerCompat.getCurrentLocation(lm, provider, signal, ContextCompat.getMainExecutor(app)) { location ->
                    if (cont.isActive) cont.resume(location)
                }
            } catch (_: Exception) {
                if (cont.isActive) cont.resume(null)
            }
        }
    }

    /** 住所（取れれば）。Geocoder が無い端末・通信できないときは null。 */
    private suspend fun address(location: Location, timeoutMs: Long): String? {
        if (!Geocoder.isPresent()) return null
        val geocoder = Geocoder(app, Locale.JAPAN)
        val found: Address? = withTimeoutOrNull(timeoutMs) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                suspendCancellableCoroutine { cont ->
                    geocoder.getFromLocation(
                        location.latitude,
                        location.longitude,
                        1,
                        object : Geocoder.GeocodeListener {
                            override fun onGeocode(addresses: MutableList<Address>) {
                                if (cont.isActive) cont.resume(addresses.firstOrNull())
                            }

                            override fun onError(errorMessage: String?) {
                                if (cont.isActive) cont.resume(null)
                            }
                        },
                    )
                }
            } else {
                withContext(Dispatchers.IO) {
                    @Suppress("DEPRECATION")
                    runCatching { geocoder.getFromLocation(location.latitude, location.longitude, 1)?.firstOrNull() }.getOrNull()
                }
            }
        }
        return found?.let { a -> (0..a.maxAddressLineIndex).mapNotNull { a.getAddressLine(it) }.joinToString(" ").ifBlank { null } }
    }

    private companion object {
        const val MAX_LAST_KNOWN_AGE_MS = 10 * 60_000L
    }
}

/** 住所を調べる時間の上限。 */
private const val ADDRESS_WAIT_MS = 3_000L

/** ネットワーク測位（屋内でも数秒で返る）のために残しておく時間。 */
private const val NETWORK_WAIT_MS = 4_000L

/**
 * 1 つの測り方で待つ時間。[remainingMs]（結果を返すまでの残り時間）から、住所を調べる時間を残す。あとで試す測り方
 * （[rest]）にネットワーク測位があれば、その時間も残す（GPS は屋内だと時間いっぱい待っても測れないことがある）。
 */
internal fun measureWaitMs(remainingMs: Long, rest: List<String>): Long {
    val forNetwork = if (LocationManager.NETWORK_PROVIDER in rest) NETWORK_WAIT_MS else 0L
    return (remainingMs - ADDRESS_WAIT_MS - forNetwork).coerceAtLeast(0L)
}
