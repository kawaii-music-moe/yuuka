package moe.kawaiimusic.agentdesk.util

import java.time.LocalDate

private val WEEKDAYS = listOf("月", "火", "水", "木", "金", "土", "日")

/** `YYYY-MM-DD` → `12/3(木)`（PWA の timelineDayLabel と同じ）。 */
fun timelineDayLabel(day: String): String {
    val date = runCatching { LocalDate.parse(day) }.getOrNull() ?: return day
    return "${date.monthValue}/${date.dayOfMonth}(${WEEKDAYS[date.dayOfWeek.value - 1]})"
}

/** 計画の時刻（`09:00 〜 10:00` / 片方だけ / 空）。 */
fun planTimeRange(start: String?, end: String?): String = listOfNotNull(start?.ifBlank { null }, end?.ifBlank { null }).joinToString(" 〜 ")

/** 記録の時刻（`recorded_at` の `HH:MM`）。 */
fun recordTime(recordedAt: String?): String = recordedAt?.takeIf { it.length >= 16 }?.substring(11, 16).orEmpty()

/** 移動の `A → B（路線）`。 */
fun transitText(from: String?, to: String?, line: String?): String {
    val route = listOfNotNull(from?.ifBlank { null }, to?.ifBlank { null }).joinToString(" → ")
    return if (line.isNullOrBlank()) route else "$route（$line）"
}
