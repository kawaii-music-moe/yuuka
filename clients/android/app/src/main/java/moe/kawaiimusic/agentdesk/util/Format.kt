package moe.kawaiimusic.agentdesk.util

import java.text.NumberFormat
import java.time.Instant
import java.time.LocalDate
import java.time.OffsetDateTime
import java.time.YearMonth
import java.time.ZoneOffset
import java.time.ZoneId
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
import java.time.format.TextStyle
import java.util.Currency
import java.util.Locale

// client/pwa/src/utils/format.ts と同じ表示形式（ja-JP）。日付キーは必ず端末のローカル日付で作る
// （UTC 基準だと JST の 00:00〜08:59 に 1 日ずれる・PWA issue #43 と同じ注意点）。

private val JA = Locale.JAPAN

/** 曜日の表記（1=月 … 7=日。`DayOfWeek.value - 1` で引く）。 */
val DAY_LABELS = listOf("月", "火", "水", "木", "金", "土", "日")

private val yenFormat: NumberFormat = NumberFormat.getCurrencyInstance(JA).apply {
    currency = Currency.getInstance("JPY")
    maximumFractionDigits = 0
}

/** `￥1,234`。 */
fun yen(value: Long): String = synchronized(yenFormat) { yenFormat.format(value) }

/** ISO 8601 の日時、または `YYYY-MM-DD` の日付を端末のタイムゾーンで解釈する。 */
fun parseDateTime(value: String, zone: ZoneId = ZoneId.systemDefault()): ZonedDateTime =
    runCatching { OffsetDateTime.parse(value).atZoneSameInstant(zone) }
        .recoverCatching { Instant.parse(value).atZone(zone) }
        .recoverCatching { java.time.LocalDateTime.parse(value).atZone(zone) }
        // `new Date('2026-09-24')` は UTC 0 時として解釈される（JS の仕様）。PWA と同じ結果にする。
        .getOrElse { LocalDate.parse(value.take(10)).atStartOfDay(java.time.ZoneOffset.UTC).withZoneSameInstant(zone) }

/** `9/24(水)`（PWA の `date()`）。 */
fun shortDate(value: String, zone: ZoneId = ZoneId.systemDefault()): String {
    val d = parseDateTime(value, zone)
    return "${d.monthValue}/${d.dayOfMonth}(${d.dayOfWeek.getDisplayName(TextStyle.SHORT, JA)})"
}

private val timeFormatter = DateTimeFormatter.ofPattern("HH:mm", JA)

/** `09:05`（PWA の `time()`）。 */
fun time(value: String, zone: ZoneId = ZoneId.systemDefault()): String = parseDateTime(value, zone).format(timeFormatter)

private val fullDateFormatter = DateTimeFormatter.ofPattern("yyyy/M/d", JA)

/** `2026/9/24`（`toLocaleDateString('ja-JP')`）。 */
fun fullDate(value: String, zone: ZoneId = ZoneId.systemDefault()): String = parseDateTime(value, zone).format(fullDateFormatter)

/** ローカル基準の `YYYY-MM-DD`。 */
fun localDateKey(date: LocalDate): String = date.toString()

/** ローカル基準の `YYYY-MM`。 */
fun localMonthKey(month: YearMonth): String = month.toString()

/** `2026年9月`。 */
fun monthLabel(month: YearMonth): String = "${month.year}年${month.monthValue}月"

/** 過去の会話の日付の見出し（`2026年12月2日（水）`）。`day` は `YYYY-MM-DD`。 */
fun archiveDayLabel(day: String): String {
    val date = LocalDate.parse(day)
    return "${date.year}年${date.monthValue}月${date.dayOfMonth}日（${date.dayOfWeek.getDisplayName(TextStyle.SHORT, JA)}）"
}

/**
 * 過去の会話で最初に出す日。発言のある日（新しい順）のうち、今日より前の最新の日（今日の分はチャット欄で読める）。
 * 今日しか無ければ今日、何も無ければ null。
 */
fun defaultArchiveDay(days: List<String>, today: String): String? = days.firstOrNull { it < today } ?: days.firstOrNull()

/** DatePicker の日付（UTC の 0 時のエポックミリ秒）と `YYYY-MM-DD` の相互変換。 */
fun dayToEpochMillis(day: String): Long = LocalDate.parse(day).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()

fun epochMillisToDay(millis: Long): String = Instant.ofEpochMilli(millis).atZone(ZoneOffset.UTC).toLocalDate().toString()
