package moe.kawaiimusic.agentdesk.util

import java.text.NumberFormat
import java.time.DateTimeException
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.OffsetDateTime
import java.time.YearMonth
import java.time.ZoneOffset
import java.time.ZoneId
import java.time.ZonedDateTime
import java.time.format.DateTimeFormatter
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

/**
 * ISO 8601 の日時、または `YYYY-MM-DD` の日付を端末のタイムゾーンで解釈する。解釈できなければ
 * `DateTimeParseException` を投げる。
 *
 * カレンダーの描画で予定ごとに何度も呼ばれるので、入力の形（日付だけ・オフセットあり・オフセットなし）で
 * 使う解析を 1 つに絞り、正しい形の入力では例外を起こさない。形が崩れた入力だけ、従来どおり順に試す。
 */
fun parseDateTime(value: String, zone: ZoneId = ZoneId.systemDefault()): ZonedDateTime =
    parseDateTimeByShape(value, zone) ?: parseDateTimeFallback(value, zone)

private val OFFSET_CHARS = charArrayOf('Z', 'z', '+', '-')

/** 入力の形から解析を 1 つ選ぶ。形が合わない・解析に失敗したら null。 */
private fun parseDateTimeByShape(value: String, zone: ZoneId): ZonedDateTime? {
    val t = value.indexOfFirst { it == 'T' || it == 't' }
    return try {
        when {
            t < 0 -> if (value.length == 10) LocalDate.parse(value).atUtcStartOfDay(zone) else null
            value.indexOfAny(OFFSET_CHARS, t + 1) >= 0 -> OffsetDateTime.parse(value).atZoneSameInstant(zone)
            else -> LocalDateTime.parse(value).atZone(zone)
        }
    } catch (_: DateTimeException) {
        null
    }
}

/** 形で決められなかった入力。オフセット付き → Instant → オフセットなし → 先頭 10 文字の日付の順に試す。 */
private fun parseDateTimeFallback(value: String, zone: ZoneId): ZonedDateTime =
    runCatching { OffsetDateTime.parse(value).atZoneSameInstant(zone) }
        .recoverCatching { Instant.parse(value).atZone(zone) }
        .recoverCatching { LocalDateTime.parse(value).atZone(zone) }
        .getOrElse { LocalDate.parse(value.take(10)).atUtcStartOfDay(zone) }

/** `new Date('2026-09-24')` は UTC 0 時として解釈される（JS の仕様）。PWA と同じ結果にする。 */
private fun LocalDate.atUtcStartOfDay(zone: ZoneId): ZonedDateTime = atStartOfDay(ZoneOffset.UTC).withZoneSameInstant(zone)

/** 曜日（`木`）。 */
fun weekdayLabel(day: LocalDate): String = DAY_LABELS[day.dayOfWeek.value - 1]

/** `9/24(木)`。 */
fun monthDayLabel(day: LocalDate): String = "${day.monthValue}/${day.dayOfMonth}(${weekdayLabel(day)})"

/** `2026年9月24日`。 */
fun yearMonthDayLabel(day: LocalDate): String = "${day.year}年${day.monthValue}月${day.dayOfMonth}日"

/** `9/24(木)`（PWA の `date()`）。 */
fun shortDate(value: String, zone: ZoneId = ZoneId.systemDefault()): String = monthDayLabel(parseDateTime(value, zone).toLocalDate())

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

private val DATE_KEY = Regex("""\d{4}-\d{2}-\d{2}""")

/** 画面を開くときに渡す `YYYY-MM-DD`（チャットのカードの日付）。形が違う・実在しない日は null（PWA の `dayFromQuery` と同じ）。 */
fun dayFromKey(value: String?): LocalDate? {
    if (value == null || !DATE_KEY.matches(value)) return null
    return try {
        LocalDate.parse(value)
    } catch (_: DateTimeException) {
        null
    }
}

/** `2026年9月`。 */
fun monthLabel(month: YearMonth): String = "${month.year}年${month.monthValue}月"

/** 過去の会話の日付の見出し（`2026年12月2日（水）`）。`day` は `YYYY-MM-DD`。 */
fun archiveDayLabel(day: String): String {
    val date = LocalDate.parse(day)
    return "${yearMonthDayLabel(date)}（${weekdayLabel(date)}）"
}

/**
 * 過去の会話で最初に出す日。発言のある日（新しい順）のうち、今日より前の最新の日（今日の分はチャット欄で読める）。
 * 今日しか無ければ今日、何も無ければ null。
 */
fun defaultArchiveDay(days: List<String>, today: String): String? = days.firstOrNull { it < today } ?: days.firstOrNull()

/** DatePicker の日付（UTC の 0 時のエポックミリ秒）と `YYYY-MM-DD` の相互変換。 */
fun dayToEpochMillis(day: String): Long = LocalDate.parse(day).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()

fun epochMillisToDay(millis: Long): String = Instant.ofEpochMilli(millis).atZone(ZoneOffset.UTC).toLocalDate().toString()
