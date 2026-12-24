//! バイト列の配信と、その一部だけの取得（`Range`・RFC 9110 §14）。
//!
//! 動画と音声を再生する側は、先頭や末尾の一部だけを先に読み、再生位置を動かすときも途中から読む。
//! チャットの添付とタイムラインの写真・動画が、同じ規則で答えるための 1 か所。

use std::convert::Infallible;

use axum::body::Bytes;
use axum::extract::FromRequestParts;
use axum::http::header::{ACCEPT_RANGES, CONTENT_RANGE, IF_RANGE, RANGE};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, IntoResponseParts, Response};

/// 要求の `Range`（従わなくてよいものは落としてある）。[`bytes_response`] に渡す。
///
/// GET 以外では意味を持たない。`If-Range` が付いていたら全体を返す: 配信側は `ETag` も `Last-Modified` も
/// 付けないので、条件が一致することは無い。
#[derive(Debug, Clone)]
pub struct RangeHeader(Option<String>);

impl<S: Send + Sync> FromRequestParts<S> for RangeHeader {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        if parts.method != Method::GET || parts.headers.contains_key(IF_RANGE) {
            return Ok(Self(None));
        }
        let range = parts.headers.get(RANGE).and_then(|v| v.to_str().ok());
        Ok(Self(range.map(str::to_owned)))
    }
}

/// `content` のうち、求められた範囲を返す。`headers` は中身を返すとき（200・206）だけ付け、範囲外（416）には
/// 付けない（キャッシュの指定がエラーに付かないように）。
pub fn bytes_response(
    range: &RangeHeader,
    headers: impl IntoResponseParts,
    content: Vec<u8>,
) -> Response {
    let content = Bytes::from(content);
    let len = content.len();
    let accept_ranges = [(ACCEPT_RANGES, "bytes")];
    match select(range.0.as_deref(), len) {
        Selection::Whole => (accept_ranges, headers, content).into_response(),
        Selection::Part { first, last } => (
            StatusCode::PARTIAL_CONTENT,
            accept_ranges,
            [(CONTENT_RANGE, format!("bytes {first}-{last}/{len}"))],
            headers,
            content.slice(first..=last),
        )
            .into_response(),
        Selection::OutOfBounds => (
            StatusCode::RANGE_NOT_SATISFIABLE,
            accept_ranges,
            [(CONTENT_RANGE, format!("bytes */{len}"))],
        )
            .into_response(),
    }
}

/// `Range` の指定に対して返すもの。
#[derive(Debug, PartialEq, Eq)]
enum Selection {
    /// 全体（指定が無い・読めない・範囲が複数）。
    Whole,
    /// `first` から `last` まで（両端を含む）。
    Part { first: usize, last: usize },
    /// 指定がファイルの外。
    OutOfBounds,
}

/// `len` バイトの中身から、`range` の指定で返す範囲を決める。
fn select(range: Option<&str>, len: usize) -> Selection {
    // 空のファイルには `Content-Range` で表せる範囲が無いので、指定を無視する。
    if len == 0 {
        return Selection::Whole;
    }
    let Some(range) = range.and_then(parse_single) else {
        return Selection::Whole;
    };
    let end = len - 1;
    match range {
        (Some(first), last) if first <= end => Selection::Part {
            first,
            last: last.map_or(end, |last| last.min(end)),
        },
        (None, Some(suffix)) if suffix > 0 => Selection::Part {
            first: len.saturating_sub(suffix),
            last: end,
        },
        _ => Selection::OutOfBounds,
    }
}

/// `bytes=<最初>-<最後>` を読む。最後を省くと末尾まで、最初を省くと末尾から何バイトか。
/// 範囲が複数のもの・形の合わないものは `None`。
fn parse_single(raw: &str) -> Option<(Option<usize>, Option<usize>)> {
    let (unit, spec) = raw.split_once('=')?;
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (first, last) = spec.trim().split_once('-')?;
    match (parse_position(first)?, parse_position(last)?) {
        (None, None) => None,
        (Some(first), Some(last)) if last < first => None,
        range => Some(range),
    }
}

/// 範囲の片側を読む。省かれていれば `Some(None)`、数字でなければ `None`。
fn parse_position(text: &str) -> Option<Option<usize>> {
    if text.is_empty() {
        return Some(None);
    }
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // 桁あふれは、どのファイルよりも大きい値として扱う。
    Some(Some(text.parse().unwrap_or(usize::MAX)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
    use axum::http::{HeaderMap, Request};

    fn part(first: usize, last: usize) -> Selection {
        Selection::Part { first, last }
    }

    #[test]
    fn selects_the_requested_part() {
        for (range, expected) in [
            ("bytes=0-0", part(0, 0)),
            ("bytes=0-99", part(0, 99)),
            ("bytes=10-19", part(10, 19)),
            // 終わりを省くと末尾まで。末尾を超える終わりは末尾で止める。
            ("bytes=10-", part(10, 99)),
            ("bytes=90-500", part(90, 99)),
            // 最初を省くと末尾から。全体より長ければ全体。
            ("bytes=-5", part(95, 99)),
            ("bytes=-500", part(0, 99)),
            ("Bytes= 10-19 ", part(10, 19)),
            // 桁あふれ。
            ("bytes=10-99999999999999999999999999", part(10, 99)),
            ("bytes=-99999999999999999999999999", part(0, 99)),
        ] {
            assert_eq!(select(Some(range), 100), expected, "{range}");
        }
    }

    #[test]
    fn a_range_outside_the_content_is_rejected() {
        for range in [
            "bytes=100-",
            "bytes=100-200",
            "bytes=-0",
            "bytes=99999999999999999999999999-",
        ] {
            assert_eq!(select(Some(range), 100), Selection::OutOfBounds, "{range}");
        }
    }

    #[test]
    fn unreadable_or_multiple_ranges_return_everything() {
        for range in [
            "",
            "bytes",
            "bytes=",
            "bytes=-",
            "bytes=5",
            "bytes=20-10",
            "bytes=a-b",
            "bytes=+1-5",
            "bytes=0-1,5-6",
            "items=0-5",
        ] {
            assert_eq!(select(Some(range), 100), Selection::Whole, "{range:?}");
        }
        assert_eq!(select(None, 100), Selection::Whole);
    }

    #[test]
    fn empty_content_is_always_returned_whole() {
        for range in ["bytes=0-", "bytes=0-10", "bytes=-500"] {
            assert_eq!(select(Some(range), 0), Selection::Whole, "{range}");
        }
    }

    /// 10 バイトの動画を、`method` と `headers` の要求に対して配信する。
    async fn respond(
        method: Method,
        headers: &[(&'static str, &str)],
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut request = Request::new(());
        *request.method_mut() = method;
        for (name, value) in headers {
            request.headers_mut().insert(*name, value.parse().unwrap());
        }
        let (mut parts, ()) = request.into_parts();
        let range = RangeHeader::from_request_parts(&mut parts, &())
            .await
            .unwrap();
        let response = bytes_response(
            &range,
            [(CONTENT_TYPE, "video/mp4"), (CACHE_CONTROL, "private")],
            b"0123456789".to_vec(),
        );
        let (parts, body) = response.into_parts();
        let body = axum::body::to_bytes(body, 1024).await.unwrap();
        (parts.status, parts.headers, body.to_vec())
    }

    #[tokio::test]
    async fn responses_carry_the_range_headers() {
        let (status, headers, body) = respond(Method::GET, &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"0123456789");
        assert_eq!(headers[ACCEPT_RANGES], "bytes");
        assert!(!headers.contains_key(CONTENT_RANGE));

        let (status, headers, body) = respond(Method::GET, &[("range", "bytes=2-4")]).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(body, b"234");
        assert_eq!(headers[CONTENT_RANGE], "bytes 2-4/10");
        assert_eq!(headers[CONTENT_TYPE], "video/mp4");
        assert_eq!(headers[CACHE_CONTROL], "private");

        let (status, headers, body) = respond(Method::GET, &[("range", "bytes=10-")]).await;
        assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
        assert!(body.is_empty());
        assert_eq!(headers[CONTENT_RANGE], "bytes */10");
        assert!(!headers.contains_key(CACHE_CONTROL));
    }

    #[tokio::test]
    async fn head_and_if_range_ignore_the_range() {
        let range = ("range", "bytes=2-4");
        for (method, headers) in [
            (Method::HEAD, vec![range]),
            (Method::GET, vec![range, ("if-range", "\"etag\"")]),
        ] {
            let (status, headers, _) = respond(method, &headers).await;
            assert_eq!(status, StatusCode::OK);
            assert!(!headers.contains_key(CONTENT_RANGE));
        }
    }
}
