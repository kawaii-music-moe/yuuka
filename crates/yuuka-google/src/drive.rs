//! Google Drive へのバックアップの出し入れ（送信・一覧・古い世代の削除）。
//!
//! 送信は、再開できる方式（`uploadType=resumable`）で小さく分けて行う。上限時間は 1 回の送信ごとに持ち、
//! 途中で切れたら、届いた所を確かめて続きから送る。大きさや回線の速さによらず、進んでいる限り終わる。
//!
//! 実 Google 通信は本番の OAuth 設定が無いと走らせられないため、単体テストでは確かめていない
//! （[`crate::http`] と同方針）。分けて送る手順（[`send_all`]）は、通信を差し替えて確かめる。

use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::{HeaderMap, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, LOCATION, RANGE};
use reqwest::StatusCode;

use crate::ports::GoogleError;

/// 送信を始めるエンドポイント（`drive.files.create`）。続きの送り先は、応答の `Location` で返る。
const UPLOAD_ENDPOINT: &str =
    "https://www.googleapis.com/upload/drive/v3/files?uploadType=resumable&fields=id%2CwebViewLink";
/// Drive ファイル一覧エンドポイント（`drive.files.list`）。
const FILES_ENDPOINT: &str = "https://www.googleapis.com/drive/v3/files";
/// バックアップファイルの MIME。Bot 単位の暗号化パッケージ（JSON の封筒）をそのまま置く。
const BACKUP_MIME: &str = "application/octet-stream";
/// ファイルの中身を送らない呼び出しの上限時間（`GoogleHttpClient` と揃える）。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// 1 回に送る大きさ。Drive は、最後の 1 回を除いて 256 KiB の倍数だけを受け付ける。
const CHUNK_BYTES: usize = 4 * 1024 * 1024;
/// 1 回の送信の上限時間。
const CHUNK_TIMEOUT: Duration = Duration::from_secs(60);
/// 続けてこの回数進まなければ、あきらめる。
const MAX_STALLS: u32 = 4;
/// 進まなかったあと、やり直すまでの時間（回数に応じて延ばす）。
const RETRY_PAUSE: Duration = Duration::from_secs(2);

/// バックアップの保存先のフォルダー。
pub(crate) struct DriveFolder<'a> {
    pub(crate) http: &'a reqwest::Client,
    pub(crate) access_token: &'a str,
    /// 無ければマイドライブの直下。
    pub(crate) folder_id: Option<&'a str>,
}

impl DriveFolder<'_> {
    /// `data` を新しいファイルとして置き、その `webViewLink` を返す（無ければ空文字）。
    ///
    /// # Errors
    /// 断られたとき、続けて進まなかったとき [`GoogleError::Upstream`]。
    pub(crate) async fn upload(&self, file_name: &str, data: &[u8]) -> Result<String, GoogleError> {
        let session = self.start_upload(file_name, data.len()).await?;
        let body = send_all(&session, data, RETRY_PAUSE).await?;
        Ok(parse_web_view_link(&body))
    }

    async fn start_upload(
        &self,
        file_name: &str,
        total: usize,
    ) -> Result<HttpSession<'_>, GoogleError> {
        let resp = self
            .http
            .post(UPLOAD_ENDPOINT)
            .bearer_auth(self.access_token)
            .header(CONTENT_TYPE, "application/json; charset=UTF-8")
            .header("X-Upload-Content-Type", BACKUP_MIME)
            .header("X-Upload-Content-Length", total.to_string())
            .body(drive_metadata_json(file_name, self.folder_id))
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(|e| GoogleError::Upstream(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(GoogleError::Upstream(format!(
                "drive upload start status {}",
                resp.status()
            )));
        }
        let uri = resp
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or_else(|| GoogleError::Upstream("drive upload start: no session".to_owned()))?
            .to_owned();
        Ok(HttpSession {
            http: self.http,
            access_token: self.access_token,
            uri,
        })
    }

    /// 名前が `prefix` で始まるファイルを新しい順に `generations` 件残し、古いものを消す。
    /// 失敗しても、置いたバックアップには影響しないので、次の回に任せる。
    pub(crate) async fn prune(&self, prefix: &str, generations: i64) {
        let files = self.list(prefix).await;
        for file in stale_files(&files, generations) {
            if self.delete(&file.id).await {
                tracing::info!(name = %file.name, "🗑️ [Backup] 古い世代を削除しました");
            }
        }
    }

    /// 名前が `prefix` で始まるファイルの一覧（作成の新しい順）。失敗は空一覧へ縮退する。
    async fn list(&self, prefix: &str) -> Vec<DriveFile> {
        let mut query = format!("name contains '{prefix}' and trashed=false");
        if let Some(fid) = self.folder_id {
            query.push_str(&format!(" and '{fid}' in parents"));
        }
        let params = [
            ("q", query.as_str()),
            ("fields", "files(id,name,createdTime)"),
            ("orderBy", "createdTime desc"),
            ("pageSize", "100"),
            ("spaces", "drive"),
        ];
        let resp = self
            .http
            .get(FILES_ENDPOINT)
            .query(&params)
            .bearer_auth(self.access_token)
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await;
        let Ok(resp) = resp else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(text) = resp.text().await else {
            return Vec::new();
        };
        parse_backup_files(&text, prefix)
    }

    /// ファイルを消す。消せたら `true`。
    async fn delete(&self, file_id: &str) -> bool {
        let resp = self
            .http
            .delete(format!("{FILES_ENDPOINT}/{file_id}"))
            .bearer_auth(self.access_token)
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await;
        matches!(resp, Ok(r) if r.status().is_success())
    }
}

// ─── 分けて送る ───────────────────────────────────────────────────────────────

/// 送信がどこまで進んだか。
enum Progress {
    /// 先頭からこのバイト数まで届いている。
    Received(usize),
    /// すべて届いて、ファイルになった（応答の本文）。
    Done(String),
}

/// 1 回の送信の失敗。
enum SendError {
    /// 通信の失敗・時間切れ・相手の一時的な不調。どこまで届いたかは分からない。
    Interrupted(String),
    /// 断られた。続けても直らない。
    Rejected(String),
}

/// 始めた送信の、1 回ごとの通信。
#[async_trait]
trait UploadSession: Sync {
    /// 全体 `total` バイトのうち、`offset` からの `chunk` を送る。
    async fn put(&self, offset: usize, chunk: &[u8], total: usize) -> Result<Progress, SendError>;

    /// どこまで届いているかを確かめる。
    async fn received(&self, total: usize) -> Result<Progress, SendError>;
}

/// `data` を分けて送り、最後の応答の本文を返す。
///
/// 途中で切れたら、届いた所を確かめて続きから送る。続けて [`MAX_STALLS`] 回進まなければ、あきらめる。
async fn send_all(
    session: &dyn UploadSession,
    data: &[u8],
    pause: Duration,
) -> Result<String, GoogleError> {
    let total = data.len();
    // 次に送る位置と、これまでにいちばん先まで届いた位置。
    let (mut offset, mut reached) = (0, 0);
    let mut stalls = 0;
    // 送る前に、どこまで届いたかを確かめるか。
    let mut check = false;
    loop {
        let result = if check || offset >= total {
            session.received(total).await
        } else {
            let rest = data.get(offset..).unwrap_or_default();
            session
                .put(offset, rest.get(..CHUNK_BYTES).unwrap_or(rest), total)
                .await
        };
        let reason = match result {
            Ok(Progress::Done(body)) => return Ok(body),
            Ok(Progress::Received(next)) => {
                let checked = std::mem::take(&mut check);
                offset = next;
                if next > reached {
                    reached = next;
                    stalls = 0;
                    continue;
                }
                // 確かめただけなら、続きを送る。
                if checked && next < total {
                    continue;
                }
                "no progress".to_owned()
            }
            Err(SendError::Interrupted(reason)) => {
                check = true;
                reason
            }
            Err(SendError::Rejected(reason)) => return Err(GoogleError::Upstream(reason)),
        };
        stalls += 1;
        if stalls >= MAX_STALLS {
            return Err(GoogleError::Upstream(format!(
                "drive upload stopped at {reached}/{total}: {reason}"
            )));
        }
        tokio::time::sleep(pause * stalls).await;
    }
}

/// [`UploadSession`] の本番の実装。
struct HttpSession<'a> {
    http: &'a reqwest::Client,
    access_token: &'a str,
    /// 続きの送り先。これだけで書き込めるので、ログに出さない。
    uri: String,
}

impl HttpSession<'_> {
    async fn request(
        &self,
        range: String,
        chunk: &[u8],
        limit: Duration,
    ) -> Result<Progress, SendError> {
        let resp = self
            .http
            .put(&self.uri)
            .bearer_auth(self.access_token)
            .header(CONTENT_LENGTH, chunk.len().to_string())
            .header(CONTENT_RANGE, range)
            .body(chunk.to_vec())
            .timeout(limit)
            .send()
            .await
            .map_err(|e| SendError::Interrupted(e.without_url().to_string()))?;
        read_progress(resp).await
    }
}

#[async_trait]
impl UploadSession for HttpSession<'_> {
    async fn put(&self, offset: usize, chunk: &[u8], total: usize) -> Result<Progress, SendError> {
        let last = (offset + chunk.len()).saturating_sub(1);
        self.request(
            format!("bytes {offset}-{last}/{total}"),
            chunk,
            CHUNK_TIMEOUT,
        )
        .await
    }

    async fn received(&self, total: usize) -> Result<Progress, SendError> {
        self.request(format!("bytes */{total}"), &[], REQUEST_TIMEOUT)
            .await
    }
}

/// 送信の応答を読む。まだ続きがあるときは、`Location` の無い 308 が返る。
async fn read_progress(resp: reqwest::Response) -> Result<Progress, SendError> {
    let status = resp.status();
    if status == StatusCode::PERMANENT_REDIRECT {
        return Ok(Progress::Received(received_bytes(resp.headers())));
    }
    if status.is_success() {
        // すべて届いている。本文（URL）を読めなくても、送り直すと同じファイルが 2 つできるので、済んだことにする。
        return Ok(Progress::Done(resp.text().await.unwrap_or_default()));
    }
    let reason = format!("drive upload status {status}");
    if status.is_server_error()
        || status == StatusCode::TOO_MANY_REQUESTS
        || status == StatusCode::REQUEST_TIMEOUT
    {
        Err(SendError::Interrupted(reason))
    } else {
        Err(SendError::Rejected(reason))
    }
}

/// 308 の `Range: bytes=0-<最後の位置>` から、届いたバイト数を読む。無ければ、まだ何も届いていない。
fn received_bytes(headers: &HeaderMap) -> usize {
    headers
        .get(RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("bytes=0-"))
        .and_then(|last| last.parse::<usize>().ok())
        .map_or(0, |last| last.saturating_add(1))
}

// ─── 純ロジック ───────────────────────────────────────────────────────────────

/// Drive ファイルの最小ビュー（Node `listBackupFiles` の返り値要素）。
#[derive(Debug, Clone, PartialEq, Eq)]
struct DriveFile {
    id: String,
    name: String,
}

/// 保持世代数を超える古いバックアップ（作成の新しい順で `generations` 件目以降。最低 1 件は残す）。
fn stale_files(files: &[DriveFile], generations: i64) -> Vec<DriveFile> {
    let keep = usize::try_from(generations.max(1)).unwrap_or(usize::MAX);
    files.iter().skip(keep).cloned().collect()
}

/// Drive ファイルメタデータ JSON（`{name, mimeType, parents?}`・Node `fileMetadata`）。
fn drive_metadata_json(file_name: &str, folder_id: Option<&str>) -> String {
    let mut meta = serde_json::Map::new();
    meta.insert(
        "name".to_owned(),
        serde_json::Value::String(file_name.to_owned()),
    );
    meta.insert(
        "mimeType".to_owned(),
        serde_json::Value::String(BACKUP_MIME.to_owned()),
    );
    if let Some(fid) = folder_id {
        meta.insert(
            "parents".to_owned(),
            serde_json::Value::Array(vec![serde_json::Value::String(fid.to_owned())]),
        );
    }
    serde_json::Value::Object(meta).to_string()
}

/// `files.create` 応答 JSON から `webViewLink` を抜く（不在は空文字・Node `data.webViewLink || ""`）。
fn parse_web_view_link(body: &str) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| {
            v.get("webViewLink")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

/// `files.list` 応答 JSON を [`DriveFile`] へ写像する（`id` と `name` の両方があり、かつ名前が
/// プレフィックスで始まるものだけ・Node の `filter`）。順序は応答（createdTime desc）を保つ。
fn parse_backup_files(body: &str, prefix: &str) -> Vec<DriveFile> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return Vec::new();
    };
    let Some(files) = value.get("files").and_then(serde_json::Value::as_array) else {
        return Vec::new();
    };
    files
        .iter()
        .filter_map(|f| {
            let id = f.get("id").and_then(serde_json::Value::as_str)?;
            let name = f.get("name").and_then(serde_json::Value::as_str)?;
            if !name.starts_with(prefix) {
                return None;
            }
            Some(DriveFile {
                id: id.to_owned(),
                name: name.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;

    /// バックアップのファイル名の先頭（一覧の絞り込みの確認に使う）。
    const PREFIX: &str = "yuuka_backup_";

    /// 1 回の送信で起こす失敗。
    enum Fault {
        /// このバイト数だけ届いてから切れる。
        CutAfter(usize),
        /// すべて届くが、応答が返らない。
        LoseReply,
        /// 断る。
        Reject,
    }

    /// 受け取った中身を溜める、偽の送り先。`faults` を先頭から 1 回ずつ使い、尽きたら成功する。
    struct FakeSession {
        stored: Mutex<Vec<u8>>,
        faults: Mutex<VecDeque<Fault>>,
        /// 送られてきた 1 回ごとの大きさ。
        chunks: Mutex<Vec<usize>>,
    }

    impl FakeSession {
        fn new(faults: Vec<Fault>) -> Self {
            Self {
                stored: Mutex::new(Vec::new()),
                faults: Mutex::new(faults.into()),
                chunks: Mutex::new(Vec::new()),
            }
        }

        fn progress(&self, total: usize) -> Progress {
            let len = self.stored.lock().unwrap().len();
            if len == total {
                Progress::Done("done".to_owned())
            } else {
                Progress::Received(len)
            }
        }
    }

    #[async_trait]
    impl UploadSession for FakeSession {
        async fn put(
            &self,
            offset: usize,
            chunk: &[u8],
            total: usize,
        ) -> Result<Progress, SendError> {
            self.chunks.lock().unwrap().push(chunk.len());
            let fault = self.faults.lock().unwrap().pop_front();
            let cut = || Err(SendError::Interrupted("cut".to_owned()));
            let arrived = match &fault {
                Some(Fault::CutAfter(n)) => &chunk[..*n],
                Some(Fault::Reject) => return Err(SendError::Rejected("no".to_owned())),
                Some(Fault::LoseReply) | None => chunk,
            };
            {
                let mut stored = self.stored.lock().unwrap();
                // 届いている所の続きでなければ、中身が壊れる。
                let expected = stored.len();
                if offset != expected {
                    return Err(SendError::Rejected(format!("{offset} != {expected}")));
                }
                stored.extend_from_slice(arrived);
            }
            if fault.is_some() {
                return cut();
            }
            Ok(self.progress(total))
        }

        async fn received(&self, total: usize) -> Result<Progress, SendError> {
            Ok(self.progress(total))
        }
    }

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[tokio::test]
    async fn large_data_is_sent_in_bounded_chunks() {
        let session = FakeSession::new(Vec::new());
        let data = data(CHUNK_BYTES * 2 + 10);
        let body = send_all(&session, &data, Duration::ZERO).await.unwrap();
        assert_eq!(body, "done");
        assert_eq!(
            *session.chunks.lock().unwrap(),
            [CHUNK_BYTES, CHUNK_BYTES, 10]
        );
        assert_eq!(CHUNK_BYTES % (256 * 1024), 0, "Drive の決まり");
        assert!(*session.stored.lock().unwrap() == data);
    }

    #[tokio::test]
    async fn interrupted_uploads_continue_from_what_arrived() {
        // 途中まで届いて切れる・1 バイトも届かない・最後の応答だけ失う、のどれでも、中身は 1 回分だけになる。
        let session = FakeSession::new(vec![
            Fault::CutAfter(256 * 1024),
            Fault::CutAfter(0),
            Fault::LoseReply,
        ]);
        let data = data(CHUNK_BYTES);
        let body = send_all(&session, &data, Duration::ZERO).await.unwrap();
        assert_eq!(body, "done");
        assert!(*session.stored.lock().unwrap() == data);
    }

    #[tokio::test]
    async fn gives_up_only_when_nothing_moves() {
        // 切れても少しずつ進むあいだは、あきらめない。
        let slow = (0..20).map(|_| Fault::CutAfter(1)).collect();
        assert!(
            send_all(&FakeSession::new(slow), &data(100), Duration::ZERO)
                .await
                .is_ok()
        );

        let stuck = FakeSession::new((0..20).map(|_| Fault::CutAfter(0)).collect());
        assert!(send_all(&stuck, &data(100), Duration::ZERO).await.is_err());
        assert_eq!(stuck.chunks.lock().unwrap().len(), MAX_STALLS as usize);
    }

    #[tokio::test]
    async fn rejected_uploads_stop_at_once() {
        let session = FakeSession::new(vec![Fault::Reject]);
        assert!(send_all(&session, &data(100), Duration::ZERO)
            .await
            .is_err());
        assert_eq!(session.chunks.lock().unwrap().len(), 1);
    }

    #[test]
    fn received_bytes_reads_the_range_header() {
        let with = |value: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert(RANGE, reqwest::header::HeaderValue::from_static(value));
            received_bytes(&headers)
        };
        assert_eq!(with("bytes=0-524287"), 524_288);
        assert_eq!(with("garbage"), 0);
        assert_eq!(received_bytes(&HeaderMap::new()), 0);
    }

    fn files(names: &[&str]) -> Vec<DriveFile> {
        names
            .iter()
            .enumerate()
            .map(|(i, n)| DriveFile {
                id: format!("id{i}"),
                name: (*n).to_owned(),
            })
            .collect()
    }

    #[test]
    fn stale_files_selects_beyond_generations() {
        // createdTime desc 前提。5 世代あり generations=3 → 4,5 件目（index 3,4）が古い＝削除対象。
        let list = files(&["f5", "f4", "f3", "f2", "f1"]);
        let stale = stale_files(&list, 3);
        assert_eq!(stale.len(), 2);
        assert_eq!(stale[0].name, "f2");
        assert_eq!(stale[1].name, "f1");
    }

    #[test]
    fn stale_files_keeps_all_when_within_generations() {
        let list = files(&["f3", "f2", "f1"]);
        assert!(stale_files(&list, 3).is_empty());
        assert!(stale_files(&list, 7).is_empty());
    }

    #[test]
    fn stale_files_clamps_generations_to_min_one() {
        // generations=0 は 1 にクランプ → 先頭 1 件を残し残りを削除。
        let list = files(&["f3", "f2", "f1"]);
        let stale = stale_files(&list, 0);
        assert_eq!(stale.len(), 2);
        assert_eq!(stale[0].name, "f2");
    }

    #[test]
    fn drive_metadata_includes_parents_only_when_folder_present() {
        let with = drive_metadata_json("yuuka_backup_x.zip", Some("FOLDER1"));
        let v: serde_json::Value = serde_json::from_str(&with).unwrap();
        assert_eq!(v["name"], "yuuka_backup_x.zip");
        assert_eq!(v["mimeType"], "application/octet-stream");
        assert_eq!(v["parents"], serde_json::json!(["FOLDER1"]));

        let without = drive_metadata_json("yuuka_backup_x.zip", None);
        let v2: serde_json::Value = serde_json::from_str(&without).unwrap();
        assert!(v2.get("parents").is_none());
    }

    #[test]
    fn parse_web_view_link_extracts_or_empty() {
        assert_eq!(
            parse_web_view_link(r#"{"id":"abc","webViewLink":"https://drive/x"}"#),
            "https://drive/x"
        );
        // webViewLink 不在 → 空文字（Node `|| ""`）。
        assert_eq!(parse_web_view_link(r#"{"id":"abc"}"#), "");
        assert_eq!(parse_web_view_link("garbage"), "");
    }

    #[test]
    fn parse_backup_files_filters_prefix_and_maps() {
        let body = r#"{
            "files":[
                {"id":"1","name":"yuuka_backup_20260612_010000.zip","createdTime":"2026-06-12T01:00:00Z"},
                {"id":"2","name":"other_file.zip","createdTime":"2026-06-11T01:00:00Z"},
                {"id":"3","name":"yuuka_backup_20260611_010000.zip"},
                {"name":"yuuka_backup_no_id.zip"},
                {"id":"5"}
            ]
        }"#;
        let out = parse_backup_files(body, PREFIX);
        // プレフィックス一致 + id/name 両方あるものだけ（順序保持）。
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].id, "1");
        assert_eq!(out[1].id, "3");
    }

    #[test]
    fn parse_backup_files_empty_on_missing_or_garbage() {
        assert!(parse_backup_files(r#"{"kind":"x"}"#, PREFIX).is_empty());
        assert!(parse_backup_files("nope", PREFIX).is_empty());
        assert!(parse_backup_files(r#"{"files":[]}"#, PREFIX).is_empty());
    }
}
