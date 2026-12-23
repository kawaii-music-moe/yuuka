//! 定期報告の天気・ニュース（Node `briefingService.runBriefingForUser` の天気/RSS 部分パリティ）。
//!
//! 天気は **Open-Meteo（api.open-meteo.com・API キー不要）**。緯度経度が無く地点名だけのときは、同じ
//! Open-Meteo のジオコーディング（geocoding-api.open-meteo.com）で地点を探す。ニュースは登録 RSS
//! フィード（SSRF ガード付き・個別失敗は無視）を [`AuxTextGenerator`] ポート越しに補助 LLM で要約し、
//! キー未設定・生成失敗・空応答時はヘッドライン列挙へ安全に縮退する。

use std::sync::OnceLock;
use std::time::Duration;

use jiff::tz::TimeZone;
use yuuka_core::aux_text::AuxTextGenerator;

use crate::model::ReportSettings;

/// 定期報告全体で接続プールを共有する（天気・地名検索・RSS）。
fn http_client() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Result<reqwest::Client, reqwest::Error>> = OnceLock::new();
    CLIENT
        .get_or_init(|| yuuka_outbound::guarded_client(Duration::from_secs(10)))
        .as_ref()
        .ok()
}

/// 天気の Embed フィールド（名前, 本文）。地点が見つからない・取得できないときは、その旨の本文にする。
pub(crate) async fn weather_field(settings: &ReportSettings) -> (String, String) {
    let coords = match (settings.weather_lat, settings.weather_lng) {
        (Some(lat), Some(lng)) => Some((lat, lng)),
        _ => match settings.location_name.as_deref() {
            Some(name) => geocode(name).await,
            None => None,
        },
    };
    let Some((lat, lng)) = coords else {
        let body = match settings.location_name.as_deref() {
            Some(name) => format!("地点「{name}」が見つかりませんでした。"),
            None => "天気の地点が設定されていません。".to_owned(),
        };
        return ("🌤️ 天気".to_owned(), body);
    };
    match fetch_weather(lat, lng).await {
        Some(days) if !days.is_empty() => {
            let location = settings
                .location_name
                .clone()
                .unwrap_or_else(|| format!("{lat}, {lng}"));
            let lines: Vec<String> = days
                .iter()
                .enumerate()
                .map(|(i, w)| {
                    let day = if i == 0 { "今日" } else { "明日" };
                    let rain = w
                        .precipitation
                        .map(|p| format!(" / 降水確率 {p}%"))
                        .unwrap_or_default();
                    format!(
                        "**{day}**: {}　{}℃〜{}℃{rain}",
                        w.label,
                        w.temp_min.round() as i64,
                        w.temp_max.round() as i64
                    )
                })
                .collect();
            (format!("🌤️ {location} の天気"), lines.join("\n"))
        }
        _ => (
            "🌤️ 天気".to_owned(),
            "天気情報の取得に失敗しました。".to_owned(),
        ),
    }
}

/// ニュースの Embed フィールド（名前, 本文）。RSS → 補助 LLM で 3〜5 件要約、失敗時はタイトル列挙。
pub(crate) async fn news_field(
    aux_text: &dyn AuxTextGenerator,
    user_id: &str,
    settings: &ReportSettings,
) -> (String, String) {
    let items = fetch_news(&settings.news_feeds, &settings.news_keywords).await;
    if items.is_empty() {
        return (
            "📰 ニュース".to_owned(),
            "フィードから記事を取得できませんでした。".to_owned(),
        );
    }
    (
        "📰 ニュース".to_owned(),
        summarize_news(aux_text, user_id, &items).await,
    )
}

// ─── 天気（Open-Meteo） ────────────────────────────────────────────────────────

/// 地点名から緯度経度を探す（Open-Meteo Geocoding・日本語名で検索し先頭の候補を使う）。
async fn geocode(name: &str) -> Option<(f64, f64)> {
    let url = reqwest::Url::parse_with_params(
        "https://geocoding-api.open-meteo.com/v1/search",
        &[
            ("name", name),
            ("count", "1"),
            ("language", "ja"),
            ("format", "json"),
        ],
    )
    .ok()?;
    let client = http_client()?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    let first = json.get("results")?.as_array()?.first()?;
    Some((
        first.get("latitude")?.as_f64()?,
        first.get("longitude")?.as_f64()?,
    ))
}

struct WeatherDay {
    label: String,
    temp_max: f64,
    temp_min: f64,
    precipitation: Option<i64>,
}

/// 今日と明日の天気の URL。日付の区切りはサーバーのタイムゾーンに合わせる。名前の分からない設定
/// （`TZ=JST-9` など）では、その地点の時刻（`auto`）に任せる。
fn forecast_url(lat: f64, lng: f64, tz: &TimeZone) -> Option<reqwest::Url> {
    reqwest::Url::parse_with_params(
        "https://api.open-meteo.com/v1/forecast",
        &[
            ("latitude", lat.to_string().as_str()),
            ("longitude", lng.to_string().as_str()),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max",
            ),
            ("timezone", tz.iana_name().unwrap_or("auto")),
            ("forecast_days", "2"),
        ],
    )
    .ok()
}

async fn fetch_weather(lat: f64, lng: f64) -> Option<Vec<WeatherDay>> {
    let url = forecast_url(lat, lng, &TimeZone::system())?;
    let client = http_client()?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().await.ok()?;
    let daily = json.get("daily")?;
    let times = daily.get("time")?.as_array()?;
    let codes = daily.get("weather_code").and_then(|v| v.as_array());
    let maxs = daily.get("temperature_2m_max").and_then(|v| v.as_array());
    let mins = daily.get("temperature_2m_min").and_then(|v| v.as_array());
    let precs = daily
        .get("precipitation_probability_max")
        .and_then(|v| v.as_array());

    let get_f = |arr: Option<&Vec<serde_json::Value>>, i: usize| -> f64 {
        arr.and_then(|a| a.get(i))
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(f64::NAN)
    };
    let out: Vec<WeatherDay> = (0..times.len())
        .map(|i| {
            let code = codes
                .and_then(|a| a.get(i))
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(-1);
            WeatherDay {
                label: weather_code_label(code),
                temp_max: get_f(maxs, i),
                temp_min: get_f(mins, i),
                precipitation: precs
                    .and_then(|a| a.get(i))
                    .and_then(serde_json::Value::as_i64),
            }
        })
        .collect();
    Some(out)
}

/// Open-Meteo weather_code → 日本語ラベル（Node `WEATHER_CODE_MAP`）。
fn weather_code_label(code: i64) -> String {
    let label = match code {
        0 => "快晴",
        1 => "晴れ",
        2 => "一部曇り",
        3 => "曇り",
        45 => "霧",
        48 => "着氷性の霧",
        51 => "弱い霧雨",
        53 => "霧雨",
        55 => "強い霧雨",
        56 => "弱い着氷性霧雨",
        57 => "着氷性霧雨",
        61 => "小雨",
        63 => "雨",
        65 => "大雨",
        66 => "弱い着氷性の雨",
        67 => "着氷性の雨",
        71 => "小雪",
        73 => "雪",
        75 => "大雪",
        77 => "霧雪",
        80 => "にわか雨（弱）",
        81 => "にわか雨",
        82 => "激しいにわか雨",
        85 => "にわか雪（弱）",
        86 => "にわか雪",
        95 => "雷雨",
        96 => "雷雨（弱い雹）",
        99 => "雷雨（強い雹）",
        _ => return format!("不明({code})"),
    };
    label.to_owned()
}

// ─── ニュース（RSS） ───────────────────────────────────────────────────────────

struct NewsItem {
    title: String,
    source: String,
}

/// Node `briefingService.ts` と同じプロンプト・入力上限・フォールバックでニュース本文を作る。
async fn summarize_news(
    summarizer: &dyn AuxTextGenerator,
    user_id: &str,
    items: &[NewsItem],
) -> String {
    let source = items
        .iter()
        .take(30)
        .map(|i| format!("- [{}] {}", i.source, i.title))
        .collect::<Vec<_>>()
        .join("\n");
    let prompt = format!(
        "以下はRSSフィードから取得した最新ニュースのヘッドライン一覧です。\
         重要・有用なものを3〜5件選び、それぞれ1行（「・見出し — ひとこと補足」形式）で日本語に要約してください。\
         要約のみを出力してください。\n\n{source}"
    );
    let generated = summarizer
        .generate_aux_text(user_id, &prompt)
        .await
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty());
    let fallback = || {
        items
            .iter()
            .take(5)
            .map(|i| format!("・{}", i.title))
            .collect::<Vec<_>>()
            .join("\n")
    };
    generated
        .unwrap_or_else(fallback)
        .chars()
        .take(1024)
        .collect()
}

async fn fetch_news(feeds: &[String], keywords: &[String]) -> Vec<NewsItem> {
    let Some(client) = http_client() else {
        return Vec::new();
    };
    fetch_news_with(client, feeds, keywords, |url| async move {
        yuuka_outbound::assert_safe_outbound_url_without_dns(&url).is_ok()
    })
    .await
}

/// リダイレクトを追う上限（Node `rss-parser` の `maxRedirects` 既定値と同じ）。
const MAX_FEED_REDIRECTS: usize = 5;

/// 取得するフィード数の上限（登録順の先頭から）。
const MAX_FEEDS: usize = 10;

/// RSS を同時に取りに行く数（issue #331 項目 9）。遅いフィードがあっても待ち時間が足し算にならない。
const FEED_CONCURRENCY: usize = 4;

/// 1 フィードの本文の上限（issue #331 項目 9）。超えた分は読まずに打ち切り、先頭だけから記事を拾う。
const MAX_FEED_BYTES: usize = 2 * 1024 * 1024;

/// [`fetch_news`] の本体。`is_safe` は取得する各 URL（リダイレクト先を含む）の SSRF 検査で、
/// 本番は URL を事前検査し、client のリゾルバで接続先を検査する。テストはループバック上の擬似サーバーを
/// 「公開先」と「内部先」に見立てるために差し替える。
///
/// フィードは同時 [`FEED_CONCURRENCY`] 本まで並行に取り、記事はフィードの並び順に並べる。
async fn fetch_news_with<F, Fut>(
    client: &reqwest::Client,
    feeds: &[String],
    keywords: &[String],
    is_safe: F,
) -> Vec<NewsItem>
where
    F: Fn(String) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = bool> + Send + 'static,
{
    let is_safe = std::sync::Arc::new(is_safe);
    let mut tasks = tokio::task::JoinSet::new();
    let mut fetched: Vec<(usize, Vec<NewsItem>)> = Vec::new();
    for (index, feed) in feeds.iter().take(MAX_FEEDS).enumerate() {
        // 同時数の上限に達していたら、どれか 1 本終わるのを待ってから次を起こす。
        if tasks.len() >= FEED_CONCURRENCY {
            if let Some(done) = tasks.join_next().await {
                push_fetched(done, &mut fetched);
            }
        }
        let client = client.clone();
        let feed = feed.clone();
        let is_safe = std::sync::Arc::clone(&is_safe);
        tasks.spawn(async move { (index, fetch_feed_items(&client, &feed, &*is_safe).await) });
    }
    while let Some(done) = tasks.join_next().await {
        push_fetched(done, &mut fetched);
    }
    // 終わった順ではなく、フィードの並び順に戻す。
    fetched.sort_by_key(|(index, _)| *index);
    let items: Vec<NewsItem> = fetched.into_iter().flat_map(|(_, items)| items).collect();

    // キーワードフィルタ（指定時のみ・全滅時は先頭 5 件・Node パリティ）。
    if keywords.is_empty() {
        return items;
    }
    let filtered: Vec<NewsItem> = items
        .iter()
        .filter(|it| keywords.iter().any(|k| it.title.contains(k)))
        .map(|it| NewsItem {
            title: it.title.clone(),
            source: it.source.clone(),
        })
        .collect();
    if filtered.is_empty() {
        items.into_iter().take(5).collect()
    } else {
        filtered
    }
}

/// 終わった取得タスクの結果を集める（タスクの異常終了はそのフィードを飛ばすだけ）。
fn push_fetched(
    done: Result<(usize, Vec<NewsItem>), tokio::task::JoinError>,
    fetched: &mut Vec<(usize, Vec<NewsItem>)>,
) {
    match done {
        Ok(result) => fetched.push(result),
        Err(e) => tracing::warn!(error = %e, "RSS の取得タスクが異常終了"),
    }
}

/// 1 フィードを取得して記事（先頭 10 件）を取り出す。取れなければ空（個別失敗は無視・Node パリティ）。
async fn fetch_feed_items<F, Fut>(
    client: &reqwest::Client,
    feed: &str,
    is_safe: &F,
) -> Vec<NewsItem>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let Some(resp) = fetch_feed(client, feed, is_safe).await else {
        return Vec::new();
    };
    // Node は `feed.title || new URL(登録URL).hostname`。リダイレクト後 URL ではなく登録 URL を使う。
    let fallback_source = reqwest::Url::parse(feed)
        .ok()
        .and_then(|url| url.host_str().map(str::to_owned))
        .unwrap_or_else(|| "不明なフィード".to_owned());
    let Some(body) = read_feed_body(resp, MAX_FEED_BYTES).await else {
        return Vec::new();
    };
    let source = parse_feed_source(&body).unwrap_or(fallback_source);
    parse_feed_titles(&body)
        .into_iter()
        .take(10)
        .map(|title| NewsItem {
            title,
            source: source.clone(),
        })
        .collect()
}

/// 本文を最大 `limit` バイトまで読み、Content-Type の charset で文字列にする（`Response::text` と同じ
/// 文字コードの選び方）。上限を超えた分は読まずに打ち切る。読み取りに失敗したら `None`。
async fn read_feed_body(mut resp: reqwest::Response, limit: usize) -> Option<String> {
    let encoding = response_encoding(&resp);
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        let room = limit.saturating_sub(body.len());
        if chunk.len() > room {
            body.extend_from_slice(chunk.get(..room).unwrap_or_default());
            tracing::warn!(url = %resp.url(), limit, "RSS の本文が上限を超えたため先頭だけを使う");
            break;
        }
        body.extend_from_slice(&chunk);
    }
    let (text, _, _) = encoding.decode(&body);
    Some(text.into_owned())
}

/// Content-Type の charset から文字コードを選ぶ。無い・不明なら UTF-8（reqwest の `text()` と同じ）。
fn response_encoding(resp: &reqwest::Response) -> &'static encoding_rs::Encoding {
    resp.headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(charset_param)
        .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
        .unwrap_or(encoding_rs::UTF_8)
}

/// Content-Type の `charset` パラメータ（`text/xml; charset="Shift_JIS"` → `Shift_JIS`）。
fn charset_param(content_type: &str) -> Option<&str> {
    content_type.split(';').skip(1).find_map(|param| {
        let (key, value) = param.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| value.trim().trim_matches('"'))
    })
}

/// 1 フィードを取得し、成功（2xx）レスポンスを返す。取れなければ `None`（個別失敗は無視・Node パリティ）。
///
/// SSRF: 取得直前に DNS 解決先まで検査し、内部/予約レンジ・非 http(s) は取得しない。登録時の簡易検査は
/// ドメインを公開扱いにするため、ここで再検査する。リダイレクトは `Location` を解決して同じ検査に
/// 通してから、最大 [`MAX_FEED_REDIRECTS`] 回まで追う。
async fn fetch_feed<F, Fut>(
    client: &reqwest::Client,
    feed: &str,
    is_safe: &F,
) -> Option<reqwest::Response>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let mut url = feed.to_owned();
    for hop in 0..=MAX_FEED_REDIRECTS {
        if !is_safe(url.clone()).await {
            if hop > 0 {
                tracing::warn!(feed, redirect_to = %url, "RSS のリダイレクト先が内部アドレスのため取得しない");
            }
            return None;
        }
        let resp = client.get(&url).send().await.ok()?;
        if !resp.status().is_redirection() {
            return resp.status().is_success().then_some(resp);
        }
        let location = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())?;
        url = resp.url().join(location).ok()?.into();
    }
    tracing::warn!(feed, "RSS のリダイレクトが多すぎるため取得しない");
    None
}

/// RSS/Atom から記事タイトル群を最小抽出する（`<item>`/`<entry>` 内の最初の `<title>`）。
/// チャンネルタイトル（先頭の `<title>`）は除く。CDATA・エンティティを軽く解す。
fn parse_feed_titles(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    // <item> または <entry> 単位で分割し、各チャンクの最初の <title> を取る。
    for chunk in split_items(xml) {
        if let Some(title) = extract_first_tag(chunk, "title") {
            let t = decode_min(&title);
            if !t.is_empty() {
                out.push(t);
            }
        }
    }
    out
}

/// RSS の channel / Atom feed タイトル（最初の item/entry より前の最初の title）を取得する。
fn parse_feed_source(xml: &str) -> Option<String> {
    let end = find_ci(xml, "<item")
        .or_else(|| find_ci(xml, "<entry"))
        .unwrap_or(xml.len());
    extract_first_tag(xml.get(..end)?, "title")
        .map(|title| decode_min(&title))
        .filter(|title| !title.is_empty())
}

/// `<item ...>` / `<entry ...>` の開始位置以降を各チャンクにする（先頭のチャンネル部は捨てる）。
fn split_items(xml: &str) -> Vec<&str> {
    let mut chunks = Vec::new();
    let bytes = xml;
    let mut rest = bytes;
    loop {
        let lower_pos = find_ci(rest, "<item").or_else(|| find_ci(rest, "<entry"));
        let Some(pos) = lower_pos else { break };
        // 次の item/entry の手前までを 1 チャンクに。
        let after = rest.get(pos + 1..).unwrap_or("");
        let next = find_ci(after, "<item")
            .or_else(|| find_ci(after, "<entry"))
            .map_or(rest.len(), |n| pos + 1 + n);
        if let Some(chunk) = rest.get(pos..next) {
            chunks.push(chunk);
        }
        rest = rest.get(next..).unwrap_or("");
    }
    chunks
}

/// 大文字小文字を無視した部分文字列検索（バイト位置）。
fn find_ci(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.to_ascii_lowercase();
    let n = needle.to_ascii_lowercase();
    h.find(&n)
}

/// チャンク内の最初の `<tag ...>CONTENT</tag>` の CONTENT を取り出す（CDATA 対応）。
fn extract_first_tag(chunk: &str, tag: &str) -> Option<String> {
    let open_pat = format!("<{tag}");
    let start = find_ci(chunk, &open_pat)?;
    let after_open = chunk.get(start..)?;
    let gt = after_open.find('>')?;
    let content_start = start + gt + 1;
    let content_region = chunk.get(content_start..)?;
    let close_pat = format!("</{tag}");
    let end = find_ci(content_region, &close_pat)?;
    let raw = content_region.get(..end)?.trim();
    // CDATA を剥がす。
    let inner = raw
        .strip_prefix("<![CDATA[")
        .and_then(|s| s.strip_suffix("]]>"))
        .unwrap_or(raw);
    Some(inner.trim().to_owned())
}

/// 最小の XML エンティティ復元。
fn decode_min(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;

    #[test]
    fn forecast_uses_the_server_time_zone() {
        let timezone = |tz: &TimeZone| {
            let url = forecast_url(35.5, 139.7, tz).unwrap();
            url.query_pairs()
                .find(|(key, _)| key == "timezone")
                .map(|(_, value)| value.into_owned())
                .unwrap()
        };
        let tokyo = TimeZone::get("Asia/Tokyo").unwrap();
        assert_eq!(timezone(&tokyo), "Asia/Tokyo");
        assert_eq!(timezone(&TimeZone::UTC), "UTC");
        let unnamed = TimeZone::fixed(jiff::tz::Offset::constant(9));
        assert_eq!(timezone(&unnamed), "auto");
    }

    #[test]
    fn weather_labels_match_node() {
        assert_eq!(weather_code_label(0), "快晴");
        assert_eq!(weather_code_label(63), "雨");
        assert_eq!(weather_code_label(95), "雷雨");
        assert_eq!(weather_code_label(1234), "不明(1234)");
    }

    #[test]
    fn parse_rss_extracts_item_titles() {
        let xml = r#"<rss><channel><title>My Feed</title>
            <item><title>記事A</title><link>https://e.com/a</link></item>
            <item><title><![CDATA[記事B & C]]></title><link>https://e.com/b</link></item>
            </channel></rss>"#;
        let titles = parse_feed_titles(xml);
        assert_eq!(titles, vec!["記事A".to_owned(), "記事B & C".to_owned()]);
    }

    #[test]
    fn parse_atom_entries() {
        let xml = r#"<feed><title>Atom Feed</title>
            <entry><title>エントリ1</title><link href="https://e.com/1"/></entry></feed>"#;
        let titles = parse_feed_titles(xml);
        assert_eq!(titles, vec!["エントリ1".to_owned()]);
    }

    /// R25: 文字列の簡易検査ではドメイン扱いになるが、実際は内部アドレスへ届くフィードを取得しない。
    /// `127.1` / `2130706433` は URL 仕様で 127.0.0.1 に正規化され、`::ffff:127.0.0.1` は IPv4 の
    /// ループバックへ届く。取得直前の検査で止め、ローカルのサーバーへ 1 度も接続しないことを確かめる。
    #[tokio::test]
    async fn fetch_news_skips_feeds_reaching_internal_address() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let server_hits = Arc::clone(&hits);
        let server = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                server_hits.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let body = "<rss><channel><item><title>内部の記事</title></item></channel></rss>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });

        let feeds = vec![
            format!("http://127.1:{port}/feed.xml"),
            format!("http://2130706433:{port}/feed.xml"),
            format!("http://[::ffff:127.0.0.1]:{port}/feed.xml"),
        ];
        let items = fetch_news(&feeds, &[]).await;
        server.abort();

        assert!(items.is_empty());
        assert_eq!(hits.load(Ordering::SeqCst), 0, "内部アドレスへ接続した");
    }

    /// テスト用の HTTP サーバー。リクエストのパスを `respond` に渡して応答を返し、接続回数を数える。
    async fn spawn_feed_server(
        respond: impl Fn(&str) -> String + Send + 'static,
    ) -> (
        std::net::SocketAddr,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
        tokio::task::JoinHandle<()>,
    ) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let server_hits = Arc::clone(&hits);
        let server = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                server_hits.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 1024];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_owned();
                let _ = sock.write_all(respond(&path).as_bytes()).await;
            }
        });
        (addr, hits, server)
    }

    fn feed_response(title: &str) -> String {
        let body = format!("<rss><channel><item><title>{title}</title></item></channel></rss>");
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn redirect_response(location: &str) -> String {
        format!(
            "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    fn test_http_client() -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap()
    }

    /// 擬似サーバーのうち `public` のポートだけを公開先として通す検査（それ以外は内部扱い）。
    fn only_public(public: std::net::SocketAddr) -> impl Fn(String) -> std::future::Ready<bool> {
        move |url| {
            let port = reqwest::Url::parse(&url).ok().and_then(|u| u.port());
            std::future::ready(port == Some(public.port()))
        }
    }

    /// R25: 検査を通った公開フィードが内部アドレスへリダイレクトしても追わない（内部への接続 0 回）。
    #[tokio::test]
    async fn fetch_news_does_not_follow_redirect_to_internal_address() {
        use std::sync::atomic::Ordering;

        let (internal, internal_hits, internal_server) =
            spawn_feed_server(|_| feed_response("内部の記事")).await;
        let (public, public_hits, public_server) =
            spawn_feed_server(move |_| redirect_response(&format!("http://{internal}/feed.xml")))
                .await;

        let feeds = vec![format!("http://{public}/feed.xml")];
        let items = fetch_news_with(&test_http_client(), &feeds, &[], only_public(public)).await;
        public_server.abort();
        internal_server.abort();

        assert!(items.is_empty());
        assert_eq!(public_hits.load(Ordering::SeqCst), 1);
        assert_eq!(
            internal_hits.load(Ordering::SeqCst),
            0,
            "内部アドレスへ接続した"
        );
    }

    /// 公開先へのリダイレクト（http→https・移転など）は追って記事を取る（相対 `Location` も解決する）。
    #[tokio::test]
    async fn fetch_news_follows_redirect_to_public_address() {
        let (public, _hits, server) = spawn_feed_server(|path| match path {
            "/old.xml" => redirect_response("/moved.xml"),
            "/moved.xml" => redirect_response("/feed.xml"),
            _ => feed_response("移転先の記事"),
        })
        .await;

        let feeds = vec![format!("http://{public}/old.xml")];
        let items = fetch_news_with(&test_http_client(), &feeds, &[], only_public(public)).await;
        server.abort();

        let titles: Vec<String> = items.into_iter().map(|it| it.title).collect();
        assert_eq!(titles, vec!["移転先の記事".to_owned()]);
    }

    /// リダイレクトは最大 5 回まで（Node `rss-parser` と同じ）。それを超えるループは取得しない。
    #[tokio::test]
    async fn fetch_news_gives_up_after_too_many_redirects() {
        use std::sync::atomic::Ordering;

        let (public, hits, server) = spawn_feed_server(|_| redirect_response("/loop.xml")).await;

        let feeds = vec![format!("http://{public}/feed.xml")];
        let items = fetch_news_with(&test_http_client(), &feeds, &[], only_public(public)).await;
        server.abort();

        assert!(items.is_empty());
        assert_eq!(hits.load(Ordering::SeqCst), MAX_FEED_REDIRECTS + 1);
    }

    /// 接続ごとに並行して応答するテスト用サーバー。`respond` はパスから（応答までの遅延, 応答）を返す。
    async fn spawn_concurrent_feed_server(
        respond: impl Fn(&str) -> (Duration, String) + Send + Sync + 'static,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let respond = Arc::new(respond);
        let server = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let respond = Arc::clone(&respond);
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let path = String::from_utf8_lossy(&buf[..n])
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("/")
                        .to_owned();
                    let (delay, resp) = respond(&path);
                    tokio::time::sleep(delay).await;
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        (addr, server)
    }

    /// 遅いフィードがあっても並行に取り、記事は終わった順ではなくフィードの並び順に並ぶ。
    #[tokio::test]
    async fn fetch_news_fetches_feeds_concurrently_in_feed_order() {
        // 先頭ほど遅い（逐次なら 0.6 + 0.4 + 0.2 + 0 = 1.2 秒）。
        let (addr, server) = spawn_concurrent_feed_server(|path| {
            let n: u64 = path
                .trim_start_matches('/')
                .trim_end_matches(".xml")
                .parse()
                .unwrap_or(0);
            (
                Duration::from_millis(600u64.saturating_sub(n * 200)),
                feed_response(&format!("記事{n}")),
            )
        })
        .await;

        let feeds: Vec<String> = (0..4).map(|n| format!("http://{addr}/{n}.xml")).collect();
        let started = std::time::Instant::now();
        let items = fetch_news_with(&test_http_client(), &feeds, &[], only_public(addr)).await;
        let elapsed = started.elapsed();
        server.abort();

        let titles: Vec<String> = items.into_iter().map(|it| it.title).collect();
        assert_eq!(titles, vec!["記事0", "記事1", "記事2", "記事3"]);
        assert!(
            elapsed < Duration::from_millis(1_100),
            "並行に取っていない: {elapsed:?}"
        );
    }

    /// 本文が上限を超えるフィードは先頭だけを読む（上限より後ろの記事は拾わない）。
    #[tokio::test]
    async fn fetch_news_caps_feed_body_size() {
        let (addr, server) = spawn_concurrent_feed_server(|_| {
            let padding = "x".repeat(MAX_FEED_BYTES + 1024);
            let body = format!(
                "<rss><channel><item><title>先頭の記事</title></item>\
                 <item><description>{padding}</description></item>\
                 <item><title>上限より後ろの記事</title></item></channel></rss>"
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/rss+xml\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            (Duration::ZERO, resp)
        })
        .await;

        let feeds = vec![format!("http://{addr}/big.xml")];
        let items = fetch_news_with(&test_http_client(), &feeds, &[], only_public(addr)).await;
        server.abort();

        let titles: Vec<String> = items.into_iter().map(|it| it.title).collect();
        assert_eq!(titles, vec!["先頭の記事".to_owned()]);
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
    fn decode_min_unescapes_entities() {
        assert_eq!(decode_min("A &amp; B &lt;x&gt;"), "A & B <x>");
    }

    struct FakeNewsSummarizer {
        response: Option<String>,
        seen_prompt: std::sync::Mutex<Option<String>>,
    }

    #[async_trait]
    impl AuxTextGenerator for FakeNewsSummarizer {
        async fn generate_aux_text(&self, _user_id: &str, prompt: &str) -> Option<String> {
            *self.seen_prompt.lock().unwrap() = Some(prompt.to_owned());
            self.response.clone()
        }
    }

    #[tokio::test]
    async fn news_summary_matches_node_prompt_and_limits_input_to_30_items() {
        let items: Vec<NewsItem> = (1..=31)
            .map(|n| NewsItem {
                title: format!("記事{n}"),
                source: format!("配信元{n}"),
            })
            .collect();
        let summarizer = FakeNewsSummarizer {
            response: Some("  ・重要記事 — 補足  ".to_owned()),
            seen_prompt: std::sync::Mutex::new(None),
        };

        let text = summarize_news(&summarizer, "user-1", &items).await;

        assert_eq!(text, "・重要記事 — 補足");
        let prompt = summarizer.seen_prompt.lock().unwrap().clone().unwrap();
        assert!(prompt.contains("3〜5件"));
        assert!(prompt.contains("日本語に要約"));
        assert!(prompt.contains("- [配信元1] 記事1"));
        assert!(prompt.contains("- [配信元30] 記事30"));
        assert!(!prompt.contains("配信元31"));
    }

    #[tokio::test]
    async fn news_summary_failure_and_empty_response_fall_back_to_five_titles() {
        let items: Vec<NewsItem> = (1..=6)
            .map(|n| NewsItem {
                title: format!("記事{n}"),
                source: "配信元".to_owned(),
            })
            .collect();
        for response in [None, Some(" \n ".to_owned())] {
            let summarizer = FakeNewsSummarizer {
                response,
                seen_prompt: std::sync::Mutex::new(None),
            };
            let text = summarize_news(&summarizer, "user-1", &items).await;
            assert_eq!(text, "・記事1\n・記事2\n・記事3\n・記事4\n・記事5");
        }
    }

    #[tokio::test]
    async fn news_summary_is_clipped_to_embed_limit() {
        let summarizer = FakeNewsSummarizer {
            response: Some("あ".repeat(1025)),
            seen_prompt: std::sync::Mutex::new(None),
        };
        let items = vec![NewsItem {
            title: "記事".to_owned(),
            source: "配信元".to_owned(),
        }];

        let text = summarize_news(&summarizer, "user-1", &items).await;

        assert_eq!(text.chars().count(), 1024);
    }

    #[test]
    fn parse_feed_source_uses_channel_title() {
        let xml = "<rss><channel><title>配信元 &amp; News</title><item><title>記事</title></item></channel></rss>";
        assert_eq!(parse_feed_source(xml).as_deref(), Some("配信元 & News"));
    }
}
