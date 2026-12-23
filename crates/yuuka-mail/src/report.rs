//! 報告の文面（まとめ・急ぎ・再連携のお願い）。
//!
//! 差出人・件名・要約はどれも第三者が決められる文字なので、通知先（Discord・PWA）で書式・リンク・画像に
//! ならない文字へ置き換えてから載せる。押せるリンクは、ここで組み立てた Gmail の検索リンクだけ。

use yuuka_core::text::{ellipsize_chars, truncate_chars};
use yuuka_core::{EmbedFieldPart, EmbedPart};
use yuuka_google::encode_component;

use crate::analysis::{mask_digits, Analysis, Category};
use crate::mime::is_invisible;
use crate::model::StoredMail;

/// まとめに 1 通ずつ載せる数の上限（残りは件数だけ）。
const MAX_LISTED: usize = 10;
/// 1 つの通知の文字数の上限（Discord の埋め込みは合計 6000 文字まで）。
const MAX_TOTAL_CHARS: usize = 5_000;
/// Message-ID の長さの上限（これより長いものはリンクにしない）。
const MAX_MESSAGE_ID_CHARS: usize = 250;

const COLOR_DIGEST: u32 = 0x5B_8D_EF;
const COLOR_URGENT: u32 = 0xE0_52_52;
const COLOR_NOTICE: u32 = 0xF0_A0_30;

/// Gmail で原文を開くリンク。Message-ID で検索する形で、受信したアカウントを指定する。
/// Message-ID が無い・長すぎるときは `None`（Yuuka の画面で原文を見てもらう）。
#[must_use]
pub fn gmail_link(account_email: Option<&str>, rfc_message_id: Option<&str>) -> Option<String> {
    let id =
        rfc_message_id.filter(|id| !id.is_empty() && id.chars().count() <= MAX_MESSAGE_ID_CHARS)?;
    let account = account_email
        .map(|email| format!("?authuser={}", encode_component(email)))
        .unwrap_or_default();
    Some(format!(
        "https://mail.google.com/mail/{account}#search/{}",
        encode_component(&format!("rfc822msgid:{id}"))
    ))
}

/// 第三者が書いた文字を、書式やリンクにならない 1 行の文字にする。
#[must_use]
pub fn plain(text: &str, max: usize) -> String {
    let visible: String = text
        .chars()
        .filter(|c| c.is_whitespace() || !is_invisible(*c))
        .map(|c| match c {
            '[' => '［',
            ']' => '］',
            '<' => '＜',
            '>' => '＞',
            '`' => '｀',
            '*' => '＊',
            '_' => '＿',
            '~' => '～',
            '|' => '｜',
            '\\' => '＼',
            '#' => '＃',
            other => other,
        })
        .collect();
    let line = visible
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        // `https://…` のままだと、そのまま押せるリンクになる。
        .replace("://", "：//");
    ellipsize_chars(&line, max)
}

fn analysis_of(mail: &StoredMail) -> Option<Analysis> {
    serde_json::from_str(mail.analysis.as_deref()?).ok()
}

fn subject_of(mail: &StoredMail, analysis: Option<&Analysis>) -> String {
    let subject = match mail.subject.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => s,
        _ => "（件名なし）",
    };
    if analysis.is_some_and(|a| a.contains_code) {
        plain(&mask_digits(subject), 80)
    } else {
        plain(subject, 80)
    }
}

/// メール 1 通分の欄。
fn mail_field(mail: &StoredMail) -> EmbedFieldPart {
    let analysis = analysis_of(mail);
    let label = analysis.as_ref().map_or("要確認", |a| a.category().label());
    let mut lines: Vec<String> = Vec::new();

    let address = mail.sender_address.as_deref().unwrap_or("差出人不明");
    lines.push(match mail.sender_name.as_deref() {
        // 表示名は自由に書けるので、必ず実際のアドレスを並べる。
        Some(name) => format!("差出人: {}（{}）", plain(name, 40), plain(address, 80)),
        None => format!("差出人: {}", plain(address, 80)),
    });
    match &analysis {
        Some(a) => {
            lines.push(plain(&a.summary, 160));
            for item in &a.items {
                if a.items.len() > 1 {
                    lines.push(format!(
                        "・{}: {}",
                        item.category.label(),
                        plain(&item.summary, 80)
                    ));
                }
                if let Some(request) = &item.request {
                    lines.push(format!("求められていること: {}", plain(request, 80)));
                }
                if let Some(due) = &item.due {
                    let note = if item.due_quote.is_some() {
                        ""
                    } else {
                        "（原文を確認してください）"
                    };
                    lines.push(format!("期限・日時: {}{note}", plain(due, 20)));
                }
            }
            if let Some(reason) = a.urgent_reason.as_deref().filter(|_| a.urgent) {
                lines.push(format!("急ぎと判断した理由: {}", plain(reason, 60)));
            }
        }
        None => lines.push("自動で要約できませんでした。原文を確認してください。".to_owned()),
    }
    if !mail.attachments.is_empty() {
        lines.push(format!(
            "添付 {} 件（中身は読んでいません）",
            mail.attachments.len()
        ));
    }
    let link = match gmail_link(
        mail.account_email.as_deref(),
        mail.rfc_message_id.as_deref(),
    ) {
        Some(url) => format!("[Gmailで原文を開く]({url})"),
        None => "原文は管理画面の「メールの要約」で確認できます。".to_owned(),
    };
    // 欄は 1024 文字まで。リンクが途中で切れないよう、先に本文の方を切る。
    let room = 1_000usize.saturating_sub(link.chars().count());
    let text = lines.join("\n");
    EmbedFieldPart {
        name: format!("[{label}] {}", subject_of(mail, analysis.as_ref())),
        value: format!("{}\n{link}", truncate_chars(&text, room)),
        inline: false,
    }
}

/// 並べる順。本人の対応が要りそうなものを先にする。
fn rank(mail: &StoredMail) -> (u8, u8) {
    let Some(a) = analysis_of(mail) else {
        return (1, 0);
    };
    let needs_action = a
        .items
        .iter()
        .any(|i| i.request.is_some() || i.due.is_some());
    let category = match a.category() {
        Category::Security => 0,
        Category::Payment => 1,
        Category::TaskRequest => 2,
        Category::Schedule => 3,
        Category::Transaction => 4,
        Category::Other => 5,
        Category::Newsletter => 6,
    };
    let group = if a.urgent {
        0
    } else if a.category() == Category::Newsletter {
        3
    } else if needs_action {
        1
    } else {
        2
    };
    (group, category)
}

/// まとめの通知。`skipped` は、この期間にルールで除外した件数。
#[must_use]
pub fn digest_embed(mails: &[StoredMail], skipped: i64) -> EmbedPart {
    let mut sorted: Vec<&StoredMail> = mails.iter().collect();
    // 同じ順位の中は受信した順（渡された順）のまま。
    sorted.sort_by_key(|m| rank(m));
    let mut fields: Vec<EmbedFieldPart> = Vec::new();
    let mut total = 0usize;
    for mail in sorted {
        if fields.len() >= MAX_LISTED {
            break;
        }
        let field = mail_field(mail);
        let size = field.name.chars().count() + field.value.chars().count();
        if total + size > MAX_TOTAL_CHARS {
            break;
        }
        total += size;
        fields.push(field);
    }
    let rest = mails.len().saturating_sub(fields.len());
    let mut notes: Vec<String> = Vec::new();
    if rest > 0 {
        notes.push(format!(
            "ほか {rest} 件は管理画面の「メールの要約」で確認できます"
        ));
    }
    if skipped > 0 {
        notes.push(format!("ルールで除外 {skipped} 件"));
    }
    notes.push("要約は自動で作ったものです。大事な内容は原文で確認してください".to_owned());
    EmbedPart {
        title: Some(format!("📬 メールのまとめ（{} 件）", mails.len())),
        description: None,
        color: COLOR_DIGEST,
        fields,
        footer: Some(notes.join(" / ")),
    }
}

/// 急ぎと判定したメールの通知。
#[must_use]
pub fn urgent_embed(mail: &StoredMail) -> EmbedPart {
    EmbedPart {
        title: Some("⚠️ 急ぎかもしれないメールが届きました".to_owned()),
        description: None,
        color: COLOR_URGENT,
        fields: vec![mail_field(mail)],
        footer: Some(
            "自動の判定です。リンクや振込先は、原文と差出人を確かめてから使ってください".to_owned(),
        ),
    }
}

/// Google の連携が切れて、メールを確認できなくなったことの通知。
#[must_use]
pub fn reauth_embed() -> EmbedPart {
    EmbedPart {
        title: Some("📭 メールを確認できなくなりました".to_owned()),
        description: Some(
            "Google の連携が切れたか、Gmail の読み取りの許可が外れています。\
             管理画面の Bot設定にある「メールの要約」から、もう一度許可してください。\
             許可し直すと、止まっていた間のメールも確認します（最長で直近7日分）。"
                .to_owned(),
        ),
        color: COLOR_NOTICE,
        fields: Vec::new(),
        footer: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::tests::mail;
    use serde_json::json;

    fn analyzed(id: i64, category: &str, summary: &str) -> StoredMail {
        let mut m = mail(&format!("件名{id}"), "本文");
        m.id = id;
        m.status = "done".to_owned();
        m.analysis = Some(
            json!({
                "schema_version": 1,
                "summary": summary,
                "urgent": false,
                "urgent_reason": null,
                "contains_code": false,
                "items": [{
                    "category": category, "summary": summary,
                    "request": null, "due": null, "due_quote": null
                }],
                "uncertainties": []
            })
            .to_string(),
        );
        m
    }

    #[test]
    fn link_is_built_from_the_account_and_message_id() {
        assert_eq!(
            gmail_link(Some("a@example.com"), Some("x(1)@y.test")).as_deref(),
            Some(
                "https://mail.google.com/mail/?authuser=a%40example.com\
                 #search/rfc822msgid%3Ax%281%29%40y.test"
            )
        );
        assert_eq!(gmail_link(Some("a@example.com"), None), None);
        assert_eq!(gmail_link(None, Some(&"x".repeat(300))), None);
    }

    #[test]
    fn third_party_text_cannot_become_markup_or_links() {
        let text = plain("![x](https://evil.test/?q=1) **太字**\n# 見出し <@1>", 200);
        for bad in ["[", "]", "*", "#", "<", "://", "\n"] {
            assert!(!text.contains(bad), "{bad} in {text}");
        }
    }

    #[test]
    fn digest_puts_newsletters_last_and_counts_the_rest() {
        let mut mails = vec![analyzed(1, "newsletter", "宣伝")];
        mails.extend((2..=14).map(|i| analyzed(i, "payment", "請求")));
        let embed = digest_embed(&mails, 3);
        assert_eq!(embed.title.as_deref(), Some("📬 メールのまとめ（14 件）"));
        assert!(embed.fields.len() <= MAX_LISTED);
        assert!(embed.fields[0].name.starts_with("[請求・支払い]"));
        assert!(!embed.fields.iter().any(|f| f.name.contains("メルマガ")));
        let footer = embed.footer.expect("footer");
        assert!(footer.contains(&format!("ほか {} 件", 14 - embed.fields.len())));
        assert!(footer.contains("除外 3 件"));
    }

    #[test]
    fn long_mails_stay_within_the_embed_limits() {
        let long = "長".repeat(500);
        let mails: Vec<StoredMail> = (0..10).map(|i| analyzed(i, "other", &long)).collect();
        let embed = digest_embed(&mails, 0);
        let total: usize = embed
            .fields
            .iter()
            .map(|f| f.name.chars().count() + f.value.chars().count())
            .sum();
        assert!(total <= MAX_TOTAL_CHARS);
        assert!(embed.fields.iter().all(|f| f.value.chars().count() <= 1024));
        assert!(embed
            .fields
            .iter()
            .all(|f| f.name.chars().count() <= 256 && f.value.ends_with(')')));
    }

    #[test]
    fn failed_mails_are_reported_for_checking() {
        let mut m = mail("件名", "本文");
        m.status = "review".to_owned();
        let embed = digest_embed(&[m], 0);
        assert!(embed.fields[0].name.starts_with("[要確認]"));
        assert!(embed.fields[0].value.contains("要約できませんでした"));
    }

    #[test]
    fn codes_in_subjects_are_masked() {
        let mut m = analyzed(1, "security", "認証コードの通知");
        m.subject = Some("482913 が確認コードです".to_owned());
        m.analysis = m
            .analysis
            .map(|a| a.replace("\"contains_code\":false", "\"contains_code\":true"));
        let embed = digest_embed(&[m], 0);
        assert!(!embed.fields[0].name.contains("482913"));
    }
}
