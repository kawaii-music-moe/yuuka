//! 文字列整形・寛容な数値解釈の共通ヘルパー（Node 実装の `slice` / `toLocaleString` / `parseInt` 相当）。
//!
//! 各クレートに同じ実装が複製されていたものをここへ集約する。文字数はすべて Unicode スカラー値単位。

/// 先頭 `max` 文字までを返す（超過を示す記号は付けない・`max` 以下ならそのまま）。
#[must_use]
pub fn truncate_chars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => s.get(..i).unwrap_or(s),
        None => s,
    }
}

/// 先頭 `max` 文字まで。超過したときだけ末尾に `…` を付ける（結果は最大 `max + 1` 文字）。
#[must_use]
pub fn ellipsize_chars(s: &str, max: usize) -> String {
    let head = truncate_chars(s, max);
    if head.len() == s.len() {
        s.to_owned()
    } else {
        format!("{head}…")
    }
}

/// 整数を 3 桁区切りにする（`1234567` → `1,234,567`・負数は `-1,234`）。整数型だけを渡すこと。
#[must_use]
pub fn group_thousands(n: impl std::fmt::Display) -> String {
    let text = n.to_string();
    let (sign, digits) = match text.strip_prefix('-') {
        Some(digits) => ("-", digits),
        None => ("", text.as_str()),
    };
    let mut out = String::with_capacity(text.len() + text.len() / 3);
    out.push_str(sign);
    for (i, ch) in digits.chars().enumerate() {
        // 残り桁数が 3 の倍数になる境界（先頭を除く）でカンマを置く。
        if i != 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// JS `parseInt(s, 10)` 相当（前後の空白を除き、先頭の符号 + 連続する 10 進数字だけを読む）。
/// 数字が無い・`i64` に収まらないときは `None`。
#[must_use]
pub fn parse_int_prefix(s: &str) -> Option<i64> {
    let s = s.trim();
    let unsigned = s.strip_prefix(['+', '-']).unwrap_or(s);
    let digits = unsigned
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(unsigned.len());
    let end = s.len() - unsigned.len() + digits;
    // 符号だけ・空文字は parse が失敗して None になる。
    s.get(..end)?.parse().ok()
}

/// `encodeURIComponent` 相当（URL のクエリ値・パスの 1 区切りに入れる値のパーセントエンコード）。
#[must_use]
pub fn encode_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// Content-Type の `charset` パラメータ（`text/xml; charset="Shift_JIS"` → `Shift_JIS`）。
#[must_use]
pub fn charset_param(content_type: &str) -> Option<&str> {
    content_type.split(';').skip(1).find_map(|param| {
        let (key, value) = param.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim().trim_matches('"'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_component_encodes_reserved_and_kanji() {
        assert_eq!(encode_component("a b"), "a%20b");
        assert_eq!(encode_component("https://x/y"), "https%3A%2F%2Fx%2Fy");
        assert_eq!(encode_component("東京"), "%E6%9D%B1%E4%BA%AC");
        // unreserved は素通し。
        assert_eq!(encode_component("A-z_0.9~"), "A-z_0.9~");
    }

    #[test]
    fn charset_param_reads_content_type() {
        assert_eq!(
            charset_param("application/rss+xml; charset=Shift_JIS"),
            Some("Shift_JIS")
        );
        assert_eq!(charset_param("text/xml;Charset=\"euc-jp\""), Some("euc-jp"));
        assert_eq!(charset_param("application/rss+xml"), None);
        assert_eq!(charset_param("application/rss+xml; q=1"), None);
    }

    #[test]
    fn truncate_counts_chars_not_bytes() {
        assert_eq!(truncate_chars("あいうえお", 3), "あいう");
        assert_eq!(truncate_chars("あい", 3), "あい");
        assert_eq!(truncate_chars("あいう", 3), "あいう");
        assert_eq!(truncate_chars("abc", 0), "");
        assert_eq!(truncate_chars("", 3), "");
    }

    #[test]
    fn ellipsize_marks_only_when_cut() {
        assert_eq!(ellipsize_chars("あいうえお", 3), "あいう…");
        assert_eq!(ellipsize_chars("あいう", 3), "あいう");
        assert_eq!(ellipsize_chars("", 3), "");
    }

    #[test]
    fn group_thousands_matches_to_locale_string() {
        for (n, expected) in [
            (0, "0"),
            (999, "999"),
            (1_000, "1,000"),
            (10_000, "10,000"),
            (1_234_567, "1,234,567"),
            (-500, "-500"),
            (-1_234, "-1,234"),
        ] {
            assert_eq!(group_thousands(n), expected);
        }
    }

    #[test]
    fn parse_int_prefix_matches_js_parse_int() {
        for (s, expected) in [
            ("42", Some(42)),
            ("  -7px", Some(-7)),
            ("+5", Some(5)),
            ("3.9", Some(3)),
            ("1-2", Some(1)),
            ("abc", None),
            ("-", None),
            ("--1", None),
            ("", None),
            ("99999999999999999999", None),
        ] {
            assert_eq!(parse_int_prefix(s), expected, "{s:?}");
        }
    }
}
