//! cron 式ユーティリティ（現行 `cron-parser` / `node-cron` とのパリティ）。
//!
//! yuuka の cron スケジュールとユーザー由来の `repeat_rule` は **5-field**（分 時 日 月 曜日）で、
//! ローカル壁時計で評価される（node-cron はサーバローカル時刻で発火）。croner の
//! `find_next_occurrence(_, inclusive=false)`（= 厳密に後）を使い、`cron-parser` の `.next()`
//! （currentDate を含まない次回）と意味を合わせる。日時は他モジュールと同じ DB 文字列
//! `'YYYY-MM-DD HH:MM:SS'`（ローカル）／`'YYYY-MM-DD'` で入出力する。
//!
//! 登録時検証（各ドメインの tools / routes）と実行時判定（`yuuka-services` の定期処理）が
//! **同じ parser** を使うよう core に置く（以前は登録時だけ「空白区切り 5 個」の簡易検証で、
//! 保存できた式が実行時に壊れた式としてスキップされ得た）。

use croner::parser::{CronParser, Seconds, Year};
use croner::Cron;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, ZonedDateTime};

use crate::datetime::local_to_db;

/// 5-field cron 式を parse する（失敗は `None`＝壊れた式は呼び出し側でスキップ）。
///
/// 秒・年フィールドは許可しない（node-cron / cron-parser と同じ 5-field 限定）。
fn parse(expr: &str) -> Option<Cron> {
    CronParser::builder()
        .seconds(Seconds::Disallowed)
        .year(Year::Disallowed)
        .build()
        .parse(expr)
        .ok()
}

/// 登録時の cron 式妥当性検証（Node `cron-parser` / `node-cron` `cron.validate` パリティ）。
///
/// 実行時と同じ parser で解釈でき、かつ発火日が実在する（`2月30日` のように永久に来ない式でない）
/// ときだけ true。登録経路はこれを通すことで「保存成功 → 実行時に不正式で停止」を防ぐ。
#[must_use]
pub fn is_valid(expr: &str) -> bool {
    next_after(expr, &ZonedDateTime::now()).is_some()
}

/// `after` より **厳密に後**の次回発火ローカル時刻（`cron-parser` `.next()` パリティ）。
#[must_use]
pub fn next_after(expr: &str, after: &ZonedDateTime) -> Option<ZonedDateTime> {
    parse(expr)?.find_next_occurrence(after, false).ok()
}

/// `before` より **厳密に前**の直近の発火ローカル時刻（前回の発火）。
///
/// croner は前方探索しか持たないため、さかのぼる幅を 1 時間 → 1 日 → 8 日 → 32 日 → 400 日と
/// 広げながら、その範囲で `before` 未満の最後の発火を探す（毎分の式でも 1 時間分の走査で済む）。
/// 400 日さかのぼっても無い・壊れた式は `None`。定期報告の集計期間（前回の配信予定から今まで）に使う。
#[must_use]
pub fn previous_before(expr: &str, before: &ZonedDateTime) -> Option<ZonedDateTime> {
    const MAX_STEPS: usize = 100_000;
    let cron = parse(expr)?;
    for lookback in [
        SignedDuration::from_hours(1),
        SignedDuration::from_hours(24),
        SignedDuration::from_hours(8 * 24),
        SignedDuration::from_hours(32 * 24),
        SignedDuration::from_hours(400 * 24),
    ] {
        let start = before.checked_sub(lookback).ok()?;
        let mut last = None;
        let mut cursor = start;
        for _ in 0..MAX_STEPS {
            match cron.find_next_occurrence(&cursor, false) {
                Ok(next) if &next < before => {
                    cursor = next.clone();
                    last = Some(next);
                }
                _ => break,
            }
        }
        if last.is_some() {
            return last;
        }
    }
    None
}

/// 続けて発火するときの最短の間隔。`0 9,12 * * *` なら 3 時間、`*/7 * * * *` なら 4 分（56 分 → 0 分）。
///
/// 発火する日の時刻の並びはどの日も同じなので、「1 日の中の間隔」と「発火する日の最後 → 次に
/// 発火する日の最初」だけを見る。後者は暦が一巡する 28 年分までさかのぼらず前向きに調べ、隣り合う
/// 日を見つけた時点（それより短くならない）で打ち切る。夏時間のずれは含めない（UTC で数える）。
/// 壊れた式・その間に 2 回発火しない式は `None`。
#[must_use]
pub fn min_interval(expr: &str) -> Option<SignedDuration> {
    const DAY: SignedDuration = SignedDuration::from_hours(24);
    let cron = parse(expr)?;
    let next = |after: &ZonedDateTime| cron.find_next_occurrence(after, false).ok();
    let day = |y| {
        jiff::civil::date(y, 1, 1)
            .to_zoned_datetime(TimeZone::UTC)
            .ok()
    };
    let start = day(2024)?.checked_sub(SignedDuration::from_mins(1)).ok()?;
    let end = day(2052)?;

    // 1 日の中の間隔。
    let first = next(&start)?;
    let mut last = first.clone();
    let mut shortest: Option<SignedDuration> = None;
    let mut following = next(&last);
    while let Some(at) = following.as_ref().filter(|at| at.date() == first.date()) {
        let gap = at.duration_since(&last);
        shortest = Some(shortest.map_or(gap, |s| s.min(gap)));
        last = at.clone();
        following = next(&last);
    }

    // 日をまたぐ間隔。隣り合う日に発火するときの `overnight` が下限。
    let span = last.duration_since(&first);
    let overnight = DAY - span;
    while let Some(at) = following.filter(|at| *at < end) {
        if shortest.is_some_and(|s| s <= overnight) {
            break;
        }
        let gap = at.duration_since(&last);
        shortest = Some(shortest.map_or(gap, |s| s.min(gap)));
        last = at.checked_add(span).ok()?;
        following = next(&last);
    }
    shortest
}

/// `since` より後の予定が `now` までに来ていれば、そのうち最も新しい予定時刻を返す。来ていなければ `None`。
///
/// 毎分の処理が遅れたり、サーバーが止まっていたりしても、過ぎた予定を失わない。過ぎた予定がいくつあっても
/// 1 回にまとまる（呼び出し側は、実行したら `since` を `now` へ進める）。`max_late` を指定すると、それより
/// 前の予定は、もう意味が無いものとして数えない。壊れた式は `None`。
#[must_use]
pub fn latest_due(
    expr: &str,
    since: &ZonedDateTime,
    now: &ZonedDateTime,
    max_late: Option<SignedDuration>,
) -> Option<ZonedDateTime> {
    let oldest = max_late.and_then(|late| now.checked_sub(late).ok());
    let from = oldest.as_ref().filter(|at| *at > since).unwrap_or(since);
    let first = next_after(expr, from).filter(|at| at <= now)?;
    // `previous_before` は基準ちょうどの予定を含まないので、直後を基準にする。
    let just_after = now.checked_add(SignedDuration::from_nanos(1)).ok()?;
    previous_before(expr, &just_after).or(Some(first))
}

/// リマインド `repeat_rule` の次回 `trigger_at`（`now` 起点・DB 文字列）。
///
/// 現行 reminderEngine: `CronExpressionParser.parse(rule, {currentDate: now}).next()` → `toDbDateTime`。
/// 壊れた式は `None`（呼び出し側は単発扱い＝ `markSent` で打ち切る）。
#[must_use]
pub fn next_reminder_trigger(expr: &str, now: &ZonedDateTime) -> Option<String> {
    Some(local_to_db(&next_after(expr, now)?))
}

/// ローカル 0 時へ丸める。
fn local_midnight(dt: &ZonedDateTime) -> Option<ZonedDateTime> {
    dt.start_of_day().ok()
}

/// `from`（`'YYYY-MM-DD'` またはその接頭辞を持つ datetime）を起点カーソル（ローカル 0 時）に解く。
/// 解釈不能なら `today` の 0 時（Node は `NaN→now`。ここは安全側で当日 0 時に寄せる）。
fn parse_due_cursor(from: &str, today: &ZonedDateTime) -> Option<ZonedDateTime> {
    let date_part = from.get(0..10).unwrap_or(from);
    match Date::strptime("%Y-%m-%d", date_part) {
        Ok(d) => d.to_zoned_datetime(today.time_zone().clone()).ok(),
        Err(_) => local_midnight(today),
    }
}

/// 繰り返し（todo ルーチン / 支払い予定）の次回期日 `'YYYY-MM-DD'`。
///
/// 現行 `calcNextRecurringDueDate`: `from_due_date` を起点に次回を求め、長期停止で複数周期を
/// 跨いだ場合は **今日以降**の直近まで最大 1000 回読み飛ばす（過去期日の量産を防ぐ）。
/// 壊れた式・収束不能は `None`。
#[must_use]
pub fn next_recurring_due_date(
    expr: &str,
    from_due_date: &str,
    today: &ZonedDateTime,
) -> Option<String> {
    let cron = parse(expr)?;
    let today0 = local_midnight(today)?;
    let mut cursor = parse_due_cursor(from_due_date, today)?;
    for _ in 0..1000 {
        let next = cron.find_next_occurrence(&cursor, false).ok()?;
        if next >= today0 {
            return Some(next.strftime("%Y-%m-%d").to_string());
        }
        cursor = next;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> ZonedDateTime {
        jiff::civil::date(y, mo, d)
            .at(h, mi, 0, 0)
            .to_zoned_datetime(TimeZone::system())
            .expect("valid local time")
    }

    #[test]
    fn previous_before_finds_last_fire_strictly_before() {
        // 毎朝 7 時: 7:00 ちょうどを基準にすると前日 7:00（同時刻は含まない）。
        assert_eq!(
            previous_before("0 7 * * *", &at(2026, 10, 27, 7, 0)),
            Some(at(2026, 10, 26, 7, 0))
        );
        assert_eq!(
            previous_before("0 7 * * *", &at(2026, 10, 27, 15, 23)),
            Some(at(2026, 10, 27, 7, 0))
        );
        // 毎週日曜 21 時: 1 週間前まで広げて見つける。
        assert_eq!(
            previous_before("0 21 * * 0", &at(2026, 10, 25, 21, 0)),
            Some(at(2026, 10, 18, 21, 0))
        );
        // 毎月 1 日: 1 か月前まで。
        assert_eq!(
            previous_before("0 9 1 * *", &at(2026, 10, 1, 9, 0)),
            Some(at(2026, 9, 1, 9, 0))
        );
        // 毎分: 直前の分。
        assert_eq!(
            previous_before("* * * * *", &at(2026, 10, 27, 7, 0)),
            Some(at(2026, 10, 27, 6, 59))
        );
        assert_eq!(previous_before("bad", &at(2026, 10, 27, 7, 0)), None);
    }

    #[test]
    fn min_interval_finds_the_shortest_gap() {
        let mins = SignedDuration::from_mins;
        for (expr, want) in [
            ("* * * * *", mins(1)),
            ("*/15 * * * *", mins(15)),
            // 端数: 56 分 → 次の時の 0 分。
            ("*/7 * * * *", mins(4)),
            ("0,1 0 1 1 *", mins(1)),
            ("0 9,12 * * *", mins(180)),
            ("30 9 * * *", mins(24 * 60)),
            ("0 9 * * 1", mins(7 * 24 * 60)),
            // 平日だけ: 月〜金は 1 日おき。
            ("0 9 * * MON-FRI", mins(24 * 60)),
            // 日をまたぐ間隔のほうが短い（23:55 → 翌 0:00）。
            ("0,55 0,23 * * *", mins(5)),
            // 隣り合わない日だけなら、日をまたぐ短い間隔は起きない（同じ日の 0:00 → 0:55 が最短）。
            ("0,55 0,23 * * 1", mins(55)),
            // 月末 → 翌月 1 日。
            ("0 9 1,31 * *", mins(24 * 60)),
            // うるう年の 2/29 → 3/1 だけが隣り合う。
            ("0 0 1,29 2,3 *", mins(24 * 60)),
        ] {
            assert_eq!(min_interval(expr), Some(want), "{expr}");
        }
        assert_eq!(min_interval("not a cron"), None);
        assert_eq!(min_interval("0 0 30 2 *"), None);
    }

    #[test]
    fn is_valid_accepts_runtime_parsable_exprs() {
        for expr in [
            "0 9 * * 1",
            "* * * * *",
            "0,30 9-17 * * *",
            "*/15 * * * *",
            "0 0 27 * *",
            "0 9 * * MON-FRI",
        ] {
            assert!(is_valid(expr), "{expr} should be valid");
        }
    }

    #[test]
    fn is_valid_rejects_what_field_count_check_let_through() {
        // 旧簡易検証（空白区切り 5 個）は全て通していたが、実行時 parser は解釈できない／発火しない。
        for expr in [
            "99 99 * * *",
            "60 * * * *",
            "0 24 * * *",
            "0 0 32 * *",
            "0 0 * 13 *",
            "0 0 * * 8",
            "a b c d e",
            "0 0 30 2 *",
        ] {
            assert!(!is_valid(expr), "{expr} should be invalid");
        }
    }

    #[test]
    fn is_valid_rejects_wrong_field_count() {
        assert!(!is_valid(""));
        assert!(!is_valid("* * * *"));
        assert!(!is_valid("not a cron"));
    }

    #[test]
    fn next_after_is_strictly_after_base() {
        // 一致時刻ちょうどからの次回は「次の」発火（inclusive=false）。
        for (expr, base, want) in [
            ("0 8 * * *", at(2026, 7, 8, 8, 0), "2026-07-09 08:00:00"),
            ("* * * * *", at(2026, 7, 8, 8, 30), "2026-07-08 08:31:00"),
        ] {
            let next = next_after(expr, &base).expect("has next");
            assert_eq!(local_to_db(&next), want, "{expr}");
        }
    }

    #[test]
    fn reminder_trigger_formats_db_string() {
        // 現在 10:00、毎時 15 分 → 10:15。
        let now = at(2026, 7, 8, 10, 0);
        assert_eq!(
            next_reminder_trigger("15 * * * *", &now).as_deref(),
            Some("2026-07-08 10:15:00")
        );
    }

    #[test]
    fn broken_cron_is_none() {
        assert!(next_after("not a cron", &at(2026, 7, 8, 8, 0)).is_none());
        assert!(next_reminder_trigger("99 99 * * *", &at(2026, 7, 8, 8, 0)).is_none());
    }

    #[test]
    fn recurring_skips_past_periods_to_today() {
        // 月次「毎月1日」。起点 2026-01-01、今日 2026-07-08 → 過去周期を飛ばし 2026-08-01。
        let today = at(2026, 7, 8, 9, 0);
        let next = next_recurring_due_date("0 0 1 * *", "2026-01-01", &today).expect("has next");
        assert_eq!(next, "2026-08-01");
    }

    #[test]
    fn recurring_from_recent_due_returns_next_period() {
        // 毎日繰り返し・起点は今日、今日基準 → 翌日。
        let today = at(2026, 7, 8, 9, 0);
        let next = next_recurring_due_date("0 0 * * *", "2026-07-08", &today).expect("has next");
        assert_eq!(next, "2026-07-09");
    }

    #[test]
    fn recurring_broken_rule_is_none() {
        let today = at(2026, 7, 8, 9, 0);
        assert!(next_recurring_due_date("garbage", "2026-07-08", &today).is_none());
    }

    #[test]
    fn latest_due_picks_up_missed_runs_once() {
        let day = |h, mi| at(2026, 7, 8, h, mi);
        for (expr, since, now, want) in [
            // 予定の分ちょうど・予定の前。
            ("0 8 * * *", day(7, 59), day(8, 0), Some(day(8, 0))),
            ("0 8 * * *", day(7, 58), day(7, 59), None),
            // 前の処理が長引き、予定の分を過ぎてから見たとき。
            ("1 8 * * *", day(8, 0), day(8, 3), Some(day(8, 1))),
            // もう済ませた予定は数えない。
            ("0 8 * * *", day(8, 0), day(8, 1), None),
            // 過ぎた予定がいくつあっても、最も新しい 1 回だけ。
            ("* * * * *", day(8, 0), day(8, 3), Some(day(8, 3))),
            (
                "0 8 * * *",
                at(2026, 7, 1, 8, 0),
                day(9, 0),
                Some(day(8, 0)),
            ),
            ("not a cron", day(7, 59), day(8, 0), None),
        ] {
            assert_eq!(latest_due(expr, &since, &now, None), want, "{expr} @ {now}");
        }
    }

    #[test]
    fn latest_due_ignores_runs_older_than_the_limit() {
        let hour = Some(SignedDuration::from_hours(1));
        let since = at(2026, 7, 1, 8, 0);
        for (now, want) in [
            (at(2026, 7, 8, 8, 59), Some(at(2026, 7, 8, 8, 0))),
            (at(2026, 7, 8, 9, 0), None),
            (at(2026, 7, 8, 11, 0), None),
        ] {
            assert_eq!(latest_due("0 8 * * *", &since, &now, hour), want, "{now}");
        }
        // 起点のほうが新しければ、起点から数える。
        assert_eq!(
            latest_due(
                "0 8 * * *",
                &at(2026, 7, 8, 8, 10),
                &at(2026, 7, 8, 8, 30),
                hour
            ),
            None
        );
    }
}
