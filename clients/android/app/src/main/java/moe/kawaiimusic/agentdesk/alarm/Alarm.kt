package moe.kawaiimusic.agentdesk.alarm

import kotlinx.serialization.Serializable
import moe.kawaiimusic.agentdesk.util.DAY_LABELS
import moe.kawaiimusic.agentdesk.util.monthDayLabel
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZonedDateTime
import java.time.format.DateTimeParseException

/**
 * 端末のアラーム（通常のアラームアプリと同じ）。
 *
 * - `days` が空で `date` も無い: 次にその時刻が来たとき 1 回だけ鳴り、鳴ったらオフになる。
 * - `date`（`YYYY-MM-DD`）: その日のその時刻に 1 回だけ鳴る。
 * - `days`（1=月 … 7=日）: 毎週その曜日に鳴る。
 * - `snoozedUntil`: スヌーズ中なら次に鳴らす時刻（epoch ミリ秒）。
 */
@Serializable
data class Alarm(
    val id: Long,
    val hour: Int,
    val minute: Int,
    val days: List<Int> = emptyList(),
    val date: String? = null,
    val label: String = "",
    val enabled: Boolean = true,
    val vibrate: Boolean = true,
    val snoozeMinutes: Int = DEFAULT_SNOOZE_MINUTES,
    val snoozedUntil: Long? = null,
) {
    val repeating: Boolean get() = days.isNotEmpty()

    val timeText: String get() = "%02d:%02d".format(hour, minute)

    /** 鳴動中の画面と通知に出す名前。 */
    val displayLabel: String get() = label.ifBlank { "アラーム" }

    companion object {
        const val DEFAULT_SNOOZE_MINUTES = 10
    }
}

/** 繰り返しの説明（「毎日」「平日」「月・水・金」「12/24 のみ」「1 回」）。 */
fun Alarm.repeatText(): String = when {
    date != null -> runCatching { LocalDate.parse(date) }.getOrNull()?.let { "${it.monthValue}/${it.dayOfMonth} のみ" } ?: "1 回"
    days.isEmpty() -> "1 回"
    days.sorted() == (1..7).toList() -> "毎日"
    days.sorted() == (1..5).toList() -> "平日"
    days.sorted() == listOf(6, 7) -> "土日"
    else -> days.sorted().mapNotNull { DAY_LABELS.getOrNull(it - 1) }.joinToString("・")
}

/**
 * 次に鳴る時刻（epoch ミリ秒）。オフ・過ぎた日付指定は null。`now` より後の最初の時刻を返す。
 */
fun Alarm.nextTrigger(now: ZonedDateTime): Long? {
    if (!enabled) return null
    val snooze = snoozedUntil?.takeIf { it > now.toInstant().toEpochMilli() }
    val regular = regularNext(now)
    return listOfNotNull(snooze, regular).minOrNull()
}

private fun Alarm.regularNext(now: ZonedDateTime): Long? {
    val time = LocalTime.of(hour.coerceIn(0, 23), minute.coerceIn(0, 59))
    val zone = now.zone
    if (date != null) {
        val day = try {
            LocalDate.parse(date)
        } catch (_: DateTimeParseException) {
            return null
        }
        val at = ZonedDateTime.of(day, time, zone)
        return at.takeIf { it.isAfter(now) }?.toInstant()?.toEpochMilli()
    }
    val today = now.toLocalDate()
    for (offset in 0L..7L) {
        val day = today.plusDays(offset)
        if (days.isNotEmpty() && day.dayOfWeek.value !in days) continue
        val at = ZonedDateTime.of(day, time, zone)
        if (at.isAfter(now)) return at.toInstant().toEpochMilli()
    }
    return null
}

/** 鳴り終えたあとの状態（1 回だけのアラームはオフにし、スヌーズを解く）。 */
fun Alarm.afterRinging(): Alarm = copy(enabled = enabled && repeating, snoozedUntil = null)

/** `epochMillis` を端末の時刻で「12/24(木) 07:00」に。 */
fun formatTrigger(epochMillis: Long, zone: ZoneId = ZoneId.systemDefault()): String {
    val at = Instant.ofEpochMilli(epochMillis).atZone(zone)
    return "${monthDayLabel(at.toLocalDate())} %02d:%02d".format(at.hour, at.minute)
}

/** ISO 8601（オフセット付き）。サーバーへ返す時刻。 */
fun isoTrigger(epochMillis: Long, zone: ZoneId = ZoneId.systemDefault()): String =
    Instant.ofEpochMilli(epochMillis).atZone(zone).toOffsetDateTime().toString()

