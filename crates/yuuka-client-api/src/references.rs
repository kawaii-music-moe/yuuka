//! チャットの発言に付ける参照カード。
//!
//! 応答の中でツールが予定・収支・ToDo・ノートを登録・変更したら、その内容（日時・タイトル・金額など）を
//! カードにする（[`record_references`]）。何も登録していない応答は、本文のキーワードから関係する画面を推定し、
//! 画面を開くだけのカードを出す（[`infer_reference`]・Node `messageReferences`）。
//!
//! 推定はキーワードの部分一致（Node は正規表現だが境界指定が無いため等価・大小無視は小文字化で代替）。

use jiff::civil::{Date, Weekday};
use yuuka_core::text::{ellipsize_chars, group_thousands};
use yuuka_core::{RecordAction, RecordKind, RecordPart};

use crate::date_util::parse_local_date;
use crate::dto::ChatReferenceView;

/// カードに出すタイトル・メモの最大文字数。
const CARD_TEXT_CHARS: usize = 80;

/// `message_logs.record_refs`（[`RecordPart`] 配列の JSON）をカードにする。日付の表示で年を省くかは `today` で
/// 決める。パース失敗は空へデグレードする（履歴取得全体を 500 にしない）。
pub fn record_references(raw: Option<&str>, today: Date) -> Vec<ChatReferenceView> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    match serde_json::from_str::<Vec<RecordPart>>(raw) {
        Ok(records) => records.iter().map(|r| record_reference(r, today)).collect(),
        Err(e) => {
            tracing::warn!(error = %e, "client-api: record_refs の JSON パースに失敗（空扱い）");
            Vec::new()
        }
    }
}

fn record_reference(record: &RecordPart, today: Date) -> ChatReferenceView {
    let (kind, href) = target(record.kind);
    let starts_at = record.starts_at.as_deref().and_then(parse_when);
    let ends_at = record.ends_at.as_deref().and_then(parse_when);
    let name = ellipsize_chars(record.title.trim(), CARD_TEXT_CHARS);
    let when = starts_at.as_ref().map(|start| start.label(today));

    let (title, description) = match record.kind {
        RecordKind::Calendar => (
            name,
            starts_at
                .as_ref()
                .map(|start| range_label(start, ends_at.as_ref(), today)),
        ),
        RecordKind::Finance => {
            let category = record.category.as_deref().unwrap_or_default();
            let title = match record.amount {
                Some(amount) => format!("{category} ¥{}", group_thousands(amount)),
                None => category.to_owned(),
            };
            // メモが無い収支のタイトルはカテゴリなので、繰り返さない。
            let memo = Some(name).filter(|memo| !memo.is_empty() && memo != category);
            let parts: Vec<String> = when.into_iter().chain(memo).collect();
            (
                title.trim().to_owned(),
                (!parts.is_empty()).then(|| parts.join("・")),
            )
        }
        RecordKind::Todo => (name, when.map(|due| format!("期限 {due}"))),
        RecordKind::Note => (name, None),
    };
    ChatReferenceView {
        kind,
        title,
        description: description.unwrap_or_else(|| fallback_description(record.kind).to_owned()),
        href,
        meta: Some(action_label(record)),
        date: starts_at.map(|start| start.date.strftime("%Y-%m-%d").to_string()),
    }
}

/// カードの種類（クライアントの `ChatReference.type`）と開く画面。
fn target(kind: RecordKind) -> (&'static str, &'static str) {
    match kind {
        RecordKind::Calendar => ("calendar", "/calendar"),
        RecordKind::Finance => ("finance", "/finance"),
        RecordKind::Todo => ("todo", "/todo"),
        RecordKind::Note => ("note", "/notes"),
    }
}

fn fallback_description(kind: RecordKind) -> &'static str {
    match kind {
        RecordKind::Calendar => "カレンダーを開く",
        RecordKind::Finance => "家計を開く",
        RecordKind::Todo => "タスクの一覧を開く",
        RecordKind::Note => "共有ノートを開く",
    }
}

fn action_label(record: &RecordPart) -> &'static str {
    use RecordAction::{Added, Completed, Updated};
    match (record.kind, record.action) {
        (RecordKind::Calendar, Added) => "予定を登録",
        (RecordKind::Calendar, Updated | Completed) => "予定を変更",
        (RecordKind::Finance, Added) if record.income => "収入を記録",
        (RecordKind::Finance, Added) => "支出を記録",
        (RecordKind::Finance, Updated | Completed) if record.income => "収入を修正",
        (RecordKind::Finance, Updated | Completed) => "支出を修正",
        (RecordKind::Todo, Added) => "タスクを追加",
        (RecordKind::Todo, Updated) => "タスクを更新",
        (RecordKind::Todo, Completed) => "タスクを完了",
        (RecordKind::Note, Added) => "ノートに追記",
        (RecordKind::Note, Updated | Completed) => "ノートを更新",
    }
}

/// 記録の日時。0 時ちょうどは時刻の指定が無いものとして、日付だけを出す。
struct When {
    date: Date,
    time: Option<String>,
}

impl When {
    fn label(&self, today: Date) -> String {
        match &self.time {
            Some(time) => format!("{} {time}", date_label(self.date, today)),
            None => date_label(self.date, today),
        }
    }
}

/// `YYYY-MM-DD` か、空白か `T` 区切りで時刻が続くものを読む。
fn parse_when(raw: &str) -> Option<When> {
    let raw = raw.trim();
    let date = parse_local_date(raw.get(..10)?)?;
    let time = raw
        .get(11..16)
        .filter(|time| *time != "00:00")
        .map(str::to_owned);
    Some(When { date, time })
}

/// `12月28日(月)`。今年でなければ年も付ける。
fn date_label(date: Date, today: Date) -> String {
    let weekday = match date.weekday() {
        Weekday::Sunday => "日",
        Weekday::Monday => "月",
        Weekday::Tuesday => "火",
        Weekday::Wednesday => "水",
        Weekday::Thursday => "木",
        Weekday::Friday => "金",
        Weekday::Saturday => "土",
    };
    let day = format!("{}月{}日({weekday})", date.month(), date.day());
    if date.year() == today.year() {
        day
    } else {
        format!("{}年{day}", date.year())
    }
}

/// 予定の開始〜終了。同じ日に終わるなら終了は時刻だけにする。
fn range_label(start: &When, end: Option<&When>, today: Date) -> String {
    let from = start.label(today);
    match end {
        Some(end) if end.date != start.date => format!("{from}〜{}", end.label(today)),
        Some(When {
            time: Some(time), ..
        }) if start.time.as_ref() != Some(time) => format!("{from}〜{time}"),
        _ => from,
    }
}

/// 本文からリファレンスを 1 件だけ推定する（Node と同じ優先順位: finance → calendar → todo →
/// note・最初に一致した種別のみ）。どれにも一致しなければ `None`。
pub fn infer_reference(content: &str) -> Option<ChatReferenceView> {
    let lower = content.to_lowercase();
    let has_any = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));

    let (kind, title) = if has_any(&[
        "expense", "income", "budget", "finance", "payment", "家計", "収支", "支出", "収入",
    ]) {
        (RecordKind::Finance, "家計")
    } else if has_any(&["calendar", "schedule", "event", "予定", "カレンダー"]) {
        (RecordKind::Calendar, "カレンダー")
    } else if has_any(&["task", "todo", "to-do", "タスク"]) {
        (RecordKind::Todo, "タスク")
    } else if has_any(&["note", "memory", "ノート", "メモ"]) {
        (RecordKind::Note, "共有ノート")
    } else {
        return None;
    };
    let (kind_name, href) = target(kind);
    Some(ChatReferenceView {
        kind: kind_name,
        title: title.to_owned(),
        description: fallback_description(kind).to_owned(),
        href,
        meta: None,
        date: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn today() -> Date {
        jiff::civil::date(2026, 12, 27)
    }

    /// 保存した JSON を経由してカードにする（保存する形と読む形の一致も確かめる）。
    fn card(record: RecordPart) -> ChatReferenceView {
        let json = serde_json::to_string(&[record]).unwrap();
        record_references(Some(&json), today()).remove(0)
    }

    #[test]
    fn schedule_card_shows_title_and_time_range() {
        let base = RecordPart::new(RecordKind::Calendar, RecordAction::Added, 1, "歯医者");
        let view = card(RecordPart {
            starts_at: Some("2026-12-28 14:00:00".to_owned()),
            ends_at: Some("2026-12-28 15:00:00".to_owned()),
            ..base.clone()
        });
        assert_eq!((view.kind, view.href), ("calendar", "/calendar"));
        assert_eq!(view.meta, Some("予定を登録"));
        assert_eq!(view.title, "歯医者");
        assert_eq!(view.description, "12月28日(月) 14:00〜15:00");
        assert_eq!(view.date.as_deref(), Some("2026-12-28"));

        // 終日・年またぎ。
        let view = card(RecordPart {
            starts_at: Some("2026-12-31 00:00:00".to_owned()),
            ends_at: Some("2027-01-02 00:00:00".to_owned()),
            ..base
        });
        assert_eq!(view.description, "12月31日(木)〜2027年1月2日(土)");
    }

    #[test]
    fn finance_card_shows_category_amount_and_date() {
        let base = RecordPart {
            starts_at: Some("2026-12-27 12:30:00".to_owned()),
            category: Some("食費".to_owned()),
            amount: Some(1200),
            ..RecordPart::new(RecordKind::Finance, RecordAction::Added, 1, "ランチ")
        };
        let view = card(base.clone());
        assert_eq!(view.meta, Some("支出を記録"));
        assert_eq!(view.title, "食費 ¥1,200");
        assert_eq!(view.description, "12月27日(日) 12:30・ランチ");

        // メモが無ければカテゴリを繰り返さない。
        let view = card(RecordPart {
            title: "給与".to_owned(),
            category: Some("給与".to_owned()),
            starts_at: Some("2026-12-25".to_owned()),
            income: true,
            ..base
        });
        assert_eq!(view.meta, Some("収入を記録"));
        assert_eq!(view.description, "12月25日(金)");
    }

    #[test]
    fn todo_card_shows_due_date_when_set() {
        let base = RecordPart::new(RecordKind::Todo, RecordAction::Completed, 1, "買い物");
        let view = card(base.clone());
        assert_eq!(view.meta, Some("タスクを完了"));
        assert_eq!(view.description, "タスクの一覧を開く");
        let view = card(RecordPart {
            starts_at: Some("2026-12-30T18:00:00".to_owned()),
            ..base
        });
        assert_eq!(view.description, "期限 12月30日(水) 18:00");
    }

    #[test]
    fn broken_or_missing_records_become_no_cards() {
        assert!(record_references(None, today()).is_empty());
        assert!(record_references(Some("{broken"), today()).is_empty());
    }

    #[test]
    fn detects_finance_keywords_case_insensitive() {
        let r = infer_reference("Let's talk about your Budget this month").unwrap();
        assert_eq!(r.kind, "finance");
    }

    #[test]
    fn detects_japanese_keywords() {
        assert_eq!(
            infer_reference("今日の予定を確認しました").unwrap().kind,
            "calendar"
        );
        assert_eq!(
            infer_reference("タスクを追加しました").unwrap().kind,
            "todo"
        );
        assert_eq!(
            infer_reference("メモに残しておきますね").unwrap().kind,
            "note"
        );
        assert_eq!(
            infer_reference("収支を記録しました").unwrap().kind,
            "finance"
        );
    }

    #[test]
    fn priority_is_finance_then_calendar_then_todo_then_note() {
        // finance と calendar 両方に一致する文でも finance が優先される（Node と同順）。
        let r = infer_reference("expense and schedule both mentioned").unwrap();
        assert_eq!(r.kind, "finance");
    }

    #[test]
    fn returns_none_when_no_keyword_matches() {
        assert!(infer_reference("こんにちは、元気ですか？").is_none());
    }
}
