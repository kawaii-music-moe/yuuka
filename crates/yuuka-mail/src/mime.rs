//! Gmail の応答（MIME の木）から、保存・分類に使う項目を取り出す。
//!
//! 本文は `text/plain` を優先し、無ければ `text/html` から文字だけを取り出す。HTML はどこにも表示せず、
//! 外部の画像・リンクも読み込まない。添付は名前・種類・大きさだけを残す。

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use jiff::tz::TimeZone;
use yuuka_core::datetime::local_to_db;
use yuuka_core::text::truncate_chars;
use yuuka_google::gmail::{GmailMessage, GmailPart};

use crate::model::AttachmentInfo;

/// 保存する本文の上限（文字）。
const MAX_BODY_CHARS: usize = 100_000;
/// 保存する件名などの上限（文字）。
const MAX_HEADER_CHARS: usize = 500;
/// 保存する宛先・添付の件数の上限。
const MAX_LIST_ITEMS: usize = 50;
/// MIME の入れ子をたどる深さの上限。
const MAX_DEPTH: usize = 20;

/// 取り出した内容。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedMail {
    pub sender_name: Option<String>,
    pub sender_address: Option<String>,
    pub recipients: Vec<String>,
    pub list_id: Option<String>,
    pub rfc_message_id: Option<String>,
    pub subject: Option<String>,
    /// サーバーのローカル暦（DB 保存形式）。
    pub received_at: Option<String>,
    pub attachments: Vec<AttachmentInfo>,
    pub body_text: String,
    pub body_truncated: bool,
}

/// メールアドレス 1 件（表示名と、小文字にそろえたアドレス）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailbox {
    pub name: Option<String>,
    pub address: String,
}

/// 新着として扱うメールか。自分が送ったもの・下書き・迷惑メール・ゴミ箱・チャットは扱わない。
/// 自分宛てに送ったメールは `SENT` と `INBOX` の両方が付くので、新着として扱う。
#[must_use]
pub fn is_incoming(label_ids: &[String]) -> bool {
    let has = |label: &str| label_ids.iter().any(|l| l == label);
    if has("DRAFT") || has("SPAM") || has("TRASH") || has("CHAT") {
        return false;
    }
    !has("SENT") || has("INBOX")
}

/// Gmail のメールから、保存する内容を取り出す。日時は `tz` のローカル暦にする。
#[must_use]
pub fn parse(message: &GmailMessage, tz: &TimeZone) -> ParsedMail {
    let root = &message.payload;
    let from = header(root, "From")
        .and_then(|v| parse_mailboxes(&v).into_iter().next())
        .map(|m| (m.name, Some(m.address)))
        .unwrap_or_default();
    let mut recipients: Vec<String> = Vec::new();
    for name in ["To", "Cc", "Delivered-To"] {
        for value in headers(root, name) {
            for mailbox in parse_mailboxes(&value) {
                if recipients.len() < MAX_LIST_ITEMS && !recipients.contains(&mailbox.address) {
                    recipients.push(mailbox.address);
                }
            }
        }
    }

    let mut found = Bodies::default();
    collect(root, 0, &mut found);
    let body = if found.plain.trim().is_empty() {
        html_to_text(&found.html)
    } else {
        found.plain
    };
    let body = normalize_body(&body);
    let kept = truncate_chars(&body, MAX_BODY_CHARS);
    let truncated = kept.len() < body.len() || found.incomplete;

    ParsedMail {
        sender_name: from.0.map(|n| short(&n)),
        sender_address: from.1,
        recipients,
        list_id: header(root, "List-Id").map(|v| list_id(&v)),
        rfc_message_id: header(root, "Message-ID")
            .map(|v| v.trim().trim_matches(['<', '>']).to_owned())
            .filter(|v| !v.is_empty()),
        subject: header(root, "Subject").map(|v| short(&v)),
        received_at: message
            .internal_date
            .as_deref()
            .and_then(|ms| ms.parse::<i64>().ok())
            .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
            .map(|ts| local_to_db(&ts.to_zoned_datetime(tz.clone()))),
        attachments: found.attachments,
        body_text: kept.to_owned(),
        body_truncated: truncated,
    }
}

fn short(value: &str) -> String {
    let one_line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    truncate_chars(&one_line, MAX_HEADER_CHARS).to_owned()
}

fn headers(part: &GmailPart, name: &str) -> Vec<String> {
    part.headers
        .iter()
        .filter(|h| h.name.eq_ignore_ascii_case(name))
        .map(|h| decode_encoded_words(&h.value))
        .collect()
}

fn header(part: &GmailPart, name: &str) -> Option<String> {
    headers(part, name)
        .into_iter()
        .find(|v| !v.trim().is_empty())
}

/// `List-Id: 名前 <id.example.com>` の ID だけを小文字で取り出す（山かっこが無ければ全体）。
fn list_id(value: &str) -> String {
    let inner = value
        .rsplit_once('<')
        .and_then(|(_, rest)| rest.split_once('>'))
        .map_or(value, |(id, _)| id);
    truncate_chars(inner.trim(), MAX_HEADER_CHARS).to_lowercase()
}

/// 宛先・差出人のヘッダーをアドレスに分ける。
///
/// 表示名にアドレスらしい文字を入れて別の差出人に見せかけるメールがあるので、山かっこがあれば
/// その中だけをアドレスとし、`@` が 1 つでないもの・空白を含むものは捨てる。
#[must_use]
pub fn parse_mailboxes(value: &str) -> Vec<Mailbox> {
    let mut out = Vec::new();
    let mut name = String::new();
    let mut angle: Option<String> = None;
    let mut in_quotes = false;
    let mut in_angle = false;
    let mut escaped = false;
    // 末尾にも区切りがあるものとして、最後の 1 件も同じ処理で閉じる。
    for ch in value.chars().chain(std::iter::once(',')) {
        if escaped {
            escaped = false;
            name.push(ch);
            continue;
        }
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' if !in_angle => in_quotes = !in_quotes,
            '<' if !in_quotes => {
                in_angle = true;
                angle = Some(String::new());
            }
            '>' if in_angle => in_angle = false,
            ',' | ';' if !in_quotes && !in_angle => {
                push_mailbox(&mut out, &name, angle.take());
                name.clear();
            }
            _ => match angle.as_mut().filter(|_| in_angle) {
                Some(address) => address.push(ch),
                None => name.push(ch),
            },
        }
    }
    out
}

fn push_mailbox(out: &mut Vec<Mailbox>, name: &str, angle: Option<String>) {
    let (name, address) = match angle {
        Some(address) => (Some(name.trim()).filter(|n| !n.is_empty()), address),
        None => (None, name.to_owned()),
    };
    let address = address.trim().to_lowercase();
    let valid = address.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty() && !domain.is_empty() && !domain.contains('@')
    }) && !address.chars().any(char::is_whitespace);
    if valid {
        out.push(Mailbox {
            name: name.map(str::to_owned),
            address,
        });
    }
}

/// `=?charset?B|Q?...?=` を文字列にする（Gmail が復号済みで返す場合は何も変わらない）。
fn decode_encoded_words(value: &str) -> String {
    let mut out = String::new();
    let mut rest = value;
    let mut after_word = false;
    while let Some((before, tail)) = rest.split_once("=?") {
        match decode_word(tail) {
            Some((decoded, remaining)) => {
                // 符号化した語どうしの間の空白は、つなげて読む決まり（RFC 2047）。
                if !(after_word && before.trim().is_empty()) {
                    out.push_str(before);
                }
                out.push_str(&decoded);
                rest = remaining;
                after_word = true;
            }
            None => {
                out.push_str(before);
                out.push_str("=?");
                rest = tail;
                after_word = false;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `charset?B|Q?text?=...` を読み、復号した文字列と残りを返す。
fn decode_word(tail: &str) -> Option<(String, &str)> {
    let (charset, tail) = tail.split_once('?')?;
    let (kind, tail) = tail.split_once('?')?;
    let (text, remaining) = tail.split_once("?=")?;
    let bytes = match kind {
        "B" | "b" => base64::engine::general_purpose::STANDARD_NO_PAD
            .decode(text.trim_end_matches('='))
            .ok()?,
        "Q" | "q" => decode_q(text)?,
        _ => return None,
    };
    let charset = charset.split('*').next().unwrap_or(charset);
    Some((decode_charset(&bytes, Some(charset)), remaining))
}

fn decode_q(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        match b {
            b'_' => out.push(b' '),
            b'=' => {
                let hi = char::from(bytes.next()?).to_digit(16)?;
                let lo = char::from(bytes.next()?).to_digit(16)?;
                out.push(u8::try_from(hi * 16 + lo).ok()?);
            }
            _ => out.push(b),
        }
    }
    Some(out)
}

/// バイト列を文字列にする。
///
/// Gmail の API が本文を UTF-8 に直して返すか、元の文字コードのまま返すかは公式の資料で確かめられなかった
/// ので、両方に対応する。UTF-8 として読めればそのまま使い、読めないときだけ指定の文字コードで読む。
/// ISO-2022-JP は ASCII の範囲だけでできていて UTF-8 としても読めてしまうため、ESC の有無で見分ける。
fn decode_charset(bytes: &[u8], charset: Option<&str>) -> String {
    let declared = charset.and_then(|c| encoding_rs::Encoding::for_label(c.trim().as_bytes()));
    let escaped_jis = declared == Some(encoding_rs::ISO_2022_JP) && bytes.contains(&0x1b);
    if !escaped_jis {
        if let Ok(text) = std::str::from_utf8(bytes) {
            return text.to_owned();
        }
    }
    let encoding = declared.unwrap_or(encoding_rs::UTF_8);
    let (text, _, _) = encoding.decode(bytes);
    text.into_owned()
}

/// 木をたどって集めた本文と添付。
#[derive(Default)]
struct Bodies {
    plain: String,
    html: String,
    attachments: Vec<AttachmentInfo>,
    /// 本文の一部が別取得になっていて、ここには無い。
    incomplete: bool,
}

fn collect(part: &GmailPart, depth: usize, found: &mut Bodies) {
    if depth > MAX_DEPTH {
        found.incomplete = true;
        return;
    }
    if !part.filename.is_empty() {
        if found.attachments.len() < MAX_LIST_ITEMS {
            found.attachments.push(AttachmentInfo {
                name: short(&decode_encoded_words(&part.filename)),
                mime: truncate_chars(&part.mime_type, 100).to_owned(),
                size: part.body.size,
            });
        }
        return;
    }
    let target = match part.mime_type.to_ascii_lowercase().as_str() {
        "text/plain" => Some(&mut found.plain),
        "text/html" => Some(&mut found.html),
        _ => None,
    };
    if let Some(target) = target {
        match part.body.data.as_deref() {
            Some(data) => {
                let bytes = URL_SAFE_NO_PAD
                    .decode(data.trim_end_matches('='))
                    .unwrap_or_default();
                let charset = header(part, "Content-Type").and_then(|v| charset_param(&v));
                if !target.is_empty() {
                    target.push('\n');
                }
                target.push_str(&decode_charset(&bytes, charset.as_deref()));
            }
            None => found.incomplete |= part.body.attachment_id.is_some(),
        }
    }
    for child in &part.parts {
        collect(child, depth + 1, found);
    }
}

/// `text/plain; charset="utf-8"` の charset。
fn charset_param(content_type: &str) -> Option<String> {
    content_type.split(';').skip(1).find_map(|param| {
        let (key, value) = param.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim().trim_matches('"').to_owned())
    })
}

/// 改行をそろえ、見えない制御文字を除き、続く空行を 1 つにまとめる。
fn normalize_body(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank = 0usize;
    for line in text.lines() {
        let line: String = line.chars().filter(|c| !is_invisible(*c)).collect();
        let line = line.trim_end();
        if line.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
            if blank > 0 {
                out.push('\n');
            }
        }
        blank = 0;
        out.push_str(line);
    }
    out
}

/// 画面に出ない文字（制御文字・幅の無い文字・文字の向きを変える文字）。本文に文を隠したり、表示の順序を
/// 入れ替えたりするのに使われるので、保存と表示の前に除く。
#[must_use]
pub fn is_invisible(c: char) -> bool {
    (c.is_control() && c != '\t')
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{FEFF}'
                | '\u{E0000}'..='\u{E007F}'
        )
}

/// HTML から文字だけを取り出す（`script`・`style`・`head` の中身と、すべてのタグ・コメントを捨てる）。
fn html_to_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some((text, tail)) = rest.split_once('<') {
        push_html_text(&mut out, text);
        if let Some(comment) = tail.strip_prefix("!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        let Some((tag, after)) = tail.split_once('>') else {
            // 閉じていないタグの後ろは読めないので捨てる。
            return out;
        };
        rest = after;
        let name: String = tag
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        match name.as_str() {
            "script" | "style" | "head" | "title" if !tag.starts_with('/') => {
                rest = skip_element(rest, &name);
            }
            "br" | "p" | "div" | "tr" | "li" | "table" | "ul" | "ol" | "blockquote" | "hr"
            | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => out.push('\n'),
            "td" | "th" => out.push(' '),
            _ => {}
        }
    }
    push_html_text(&mut out, rest);
    out
}

/// `</name` の後ろまで飛ばす（無ければ最後まで）。
fn skip_element<'a>(rest: &'a str, name: &str) -> &'a str {
    let close = format!("</{name}");
    let Some(at) = rest
        .as_bytes()
        .windows(close.len())
        .position(|w| w.eq_ignore_ascii_case(close.as_bytes()))
    else {
        return "";
    };
    let tail = rest.get(at..).unwrap_or("");
    tail.split_once('>').map_or("", |(_, after)| after)
}

/// タグの間の文字を、空白を 1 つにまとめて足す。
fn push_html_text(out: &mut String, raw: &str) {
    let text = decode_entities(raw);
    let mut pending_space = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            pending_space = true;
            continue;
        }
        if pending_space && !out.is_empty() && !out.ends_with(['\n', ' ']) {
            out.push(' ');
        }
        pending_space = false;
        out.push(ch);
    }
    if pending_space && !out.is_empty() && !out.ends_with(['\n', ' ']) {
        out.push(' ');
    }
}

fn decode_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some((before, tail)) = rest.split_once('&') {
        out.push_str(before);
        // 名前は短いので、`;` は近くだけを探す。
        let entity = tail
            .char_indices()
            .take(11)
            .find(|(_, c)| *c == ';')
            .and_then(|(at, _)| {
                let c = entity_char(tail.get(..at)?)?;
                Some((c, tail.get(at + 1..)?))
            });
        match entity {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('&');
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity_char(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "yen" => '¥',
        "copy" => '©',
        "reg" => '®',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        _ => return None,
    })
}

/// 本文を、今回書かれた部分と引用に分ける。引用が見つからなければ全体を今回の部分とする。
///
/// 分け方に自信が持てないことがあるので、引用も捨てずに返す（LLM へは「過去のやり取り」と断って渡す）。
#[must_use]
pub fn split_quote(body: &str) -> (&str, &str) {
    let mut offset = 0usize;
    for line in body.split_inclusive('\n') {
        if is_quote_start(line.trim()) {
            let (fresh, quoted) = body.split_at(offset);
            if fresh.trim().is_empty() {
                // 引用の下に返事を書く形式など。分けずに全部を今回の部分とする。
                return (body, "");
            }
            return (fresh.trim_end(), quoted.trim_end());
        }
        offset += line.len();
    }
    (body, "")
}

fn is_quote_start(line: &str) -> bool {
    let lower = line.to_lowercase();
    line.starts_with('>')
        || (lower.starts_with("on ") && lower.ends_with("wrote:"))
        || (line.starts_with("20")
            && (line.ends_with(':') || line.ends_with('：'))
            && line.contains('@'))
        || (line.starts_with("---")
            && (lower.contains("original message")
                || lower.contains("forwarded message")
                || line.contains("元のメッセージ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use yuuka_google::gmail::{GmailBody, GmailHeader};

    fn b64(bytes: &[u8]) -> Option<String> {
        Some(URL_SAFE_NO_PAD.encode(bytes))
    }

    fn part(mime: &str, content_type: &str, bytes: &[u8]) -> GmailPart {
        GmailPart {
            mime_type: mime.to_owned(),
            headers: vec![GmailHeader {
                name: "Content-Type".to_owned(),
                value: content_type.to_owned(),
            }],
            body: GmailBody {
                data: b64(bytes),
                ..GmailBody::default()
            },
            ..GmailPart::default()
        }
    }

    fn mailbox(value: &str) -> Vec<(Option<String>, String)> {
        parse_mailboxes(value)
            .into_iter()
            .map(|m| (m.name, m.address))
            .collect()
    }

    #[test]
    fn labels_decide_what_counts_as_incoming() {
        let labels = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(is_incoming(&labels(&["INBOX", "UNREAD"])));
        // Gmail のフィルターで受信箱を飛ばしたメールも新着。
        assert!(is_incoming(&labels(&["Label_1"])));
        assert!(is_incoming(&labels(&["SENT", "INBOX"])));
        for ignored in [&["SENT"][..], &["DRAFT"], &["SPAM"], &["TRASH", "INBOX"]] {
            assert!(!is_incoming(&labels(ignored)), "{ignored:?}");
        }
    }

    #[test]
    fn mailboxes_use_the_real_address_not_the_display_name() {
        assert_eq!(
            mailbox("\"bank@example.com\" <evil@attacker.test>"),
            [(
                Some("bank@example.com".to_owned()),
                "evil@attacker.test".to_owned()
            )]
        );
        assert_eq!(
            mailbox("\"Yamada, Taro\" <Taro@Example.com>, plain@example.com"),
            [
                (
                    Some("Yamada, Taro".to_owned()),
                    "taro@example.com".to_owned()
                ),
                (None, "plain@example.com".to_owned()),
            ]
        );
        assert!(mailbox("a@b@c.test, no-at, <>, two words@x.test").is_empty());
    }

    #[test]
    fn encoded_words_are_decoded_and_joined() {
        // 「テスト」を 2 語に分けたもの。間の空白は消える。
        assert_eq!(
            decode_encoded_words("=?UTF-8?B?44OG?= =?utf-8?Q?=E3=82=B9=E3=83=88?= end"),
            "テスト end"
        );
        assert_eq!(decode_encoded_words("a =?b"), "a =?b");
        assert_eq!(decode_encoded_words("件名"), "件名");
    }

    #[test]
    fn body_prefers_plain_text_and_lists_attachments() {
        let message = GmailMessage {
            internal_date: Some("0".to_owned()),
            payload: GmailPart {
                mime_type: "multipart/mixed".to_owned(),
                headers: vec![
                    GmailHeader {
                        name: "from".to_owned(),
                        value: "A <a@example.com>".to_owned(),
                    },
                    GmailHeader {
                        name: "Message-Id".to_owned(),
                        value: "<x@y>".to_owned(),
                    },
                    GmailHeader {
                        name: "List-Id".to_owned(),
                        value: "News <News.Example.com>".to_owned(),
                    },
                ],
                parts: vec![
                    part("text/html", "text/html", b"<p>html</p>"),
                    part(
                        "text/plain",
                        "text/plain; charset=UTF-8",
                        "本文\r\n\r\n\r\n次".as_bytes(),
                    ),
                    GmailPart {
                        mime_type: "application/pdf".to_owned(),
                        filename: "請求書.pdf".to_owned(),
                        body: GmailBody {
                            attachment_id: Some("x".to_owned()),
                            size: 42,
                            data: None,
                        },
                        ..GmailPart::default()
                    },
                ],
                ..GmailPart::default()
            },
            ..GmailMessage::default()
        };
        let mail = parse(&message, &TimeZone::UTC);
        assert_eq!(mail.body_text, "本文\n\n次");
        assert!(!mail.body_truncated);
        assert_eq!(mail.sender_address.as_deref(), Some("a@example.com"));
        assert_eq!(mail.rfc_message_id.as_deref(), Some("x@y"));
        assert_eq!(mail.list_id.as_deref(), Some("news.example.com"));
        assert_eq!(mail.received_at.as_deref(), Some("1970-01-01 00:00:00"));
        assert_eq!(mail.attachments.len(), 1);
        assert_eq!(mail.attachments[0].name, "請求書.pdf");
        assert_eq!(mail.attachments[0].size, 42);
    }

    #[test]
    fn iso_2022_jp_is_decoded_in_either_form() {
        // 「日本」の ISO-2022-JP。
        let raw = b"\x1b$BF|K\\\x1b(B";
        assert_eq!(decode_charset(raw, Some("ISO-2022-JP")), "日本");
        // UTF-8 に直して返ってきた場合も、ヘッダーの文字コードに引きずられない。
        assert_eq!(
            decode_charset("日本".as_bytes(), Some("ISO-2022-JP")),
            "日本"
        );
        assert_eq!(decode_charset(&[0x93, 0xfa], Some("Shift_JIS")), "日");
    }

    #[test]
    fn html_keeps_only_visible_text() {
        let html = "<html><head><title>t</title><style>p{}</style></head><body>\
                    <!-- <p>隠し</p> --><p>こん&nbsp;にちは &amp; ようこそ</p>\
                    <script>alert('x')</script><div>2&#x884C;目</div></body></html>";
        let text = normalize_body(&html_to_text(html));
        assert_eq!(text, "こん にちは & ようこそ\n\n2行目");
        assert_eq!(html_to_text("a < b"), "a ");
    }

    #[test]
    fn invisible_characters_are_removed() {
        assert_eq!(normalize_body("a\u{200B}b\u{202E}c"), "abc");
    }

    #[test]
    fn quotes_are_split_from_the_new_text() {
        let body = "了解です。\n\nOn Mon, Dec 1, 2026 A <a@x.test> wrote:\n> 期限は1日です";
        let (fresh, quoted) = split_quote(body);
        assert_eq!(fresh, "了解です。");
        assert!(quoted.contains("期限は1日"));
        assert_eq!(split_quote("普通の本文"), ("普通の本文", ""));
        // 引用から始まるメールは、分けずに全部を今回の部分にする。
        assert_eq!(split_quote("> 引用\n返事").1, "");
    }
}
