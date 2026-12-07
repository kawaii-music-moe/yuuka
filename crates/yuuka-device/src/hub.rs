//! 端末（Android アプリ）連携のハブ。
//!
//! 端末は FCM で起こされたら（[`crate::push`]）、ポーリング（[`DeviceHub::poll`]）でイベントを取りに来る。
//! イベント（通知・返信・コマンド）はここに積み、積んだら端末を起こす（[`DeviceHub::set_waker`]）。
//!
//! - イベントは利用者ごとのリングバッファ（最大 [`MAX_EVENTS`] 件・[`EVENT_TTL`]）に積む。端末は
//!   最後に受け取った `seq` をカーソルとして持ち、少しの間オフラインでも取りこぼさない。
//!   サーバーが再起動するとバッファは消える（`bootId` が変わるので、端末はカーソルを読み直す）。
//! - コマンド（位置情報の取得・アラームの登録など）は [`DeviceHub::request`] で送り、端末が
//!   [`DeviceHub::complete`] で結果を返すまで待つ。古いコマンド（[`COMMAND_TTL`] 超）は配らない。
//! - 位置情報はここにもどこにも保存しない（コマンドの結果としてツールへ渡すだけ）。
//!
//! 状態はプロセス内のメモリだけに持つ（[`DeviceHub::global`]）。

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{oneshot, watch};

/// 1 回のロングポーリングで待つ最長時間（リバースプロキシの 60 秒タイムアウトより短く）。
pub const MAX_WAIT: Duration = Duration::from_secs(50);
/// 利用者ごとに保持するイベント数の上限。
pub const MAX_EVENTS: usize = 200;
/// イベントを保持する時間。
pub const EVENT_TTL: Duration = Duration::from_secs(24 * 60 * 60);
/// コマンドを端末へ配る期限（これより古いコマンドは、待っている側がもう諦めている）。
pub const COMMAND_TTL: Duration = Duration::from_secs(60);
/// 最後のポーリングからこの時間内なら、端末は接続中とみなす（ポーリングの合間・再接続の猶予）。
pub const ONLINE_GRACE: Duration = Duration::from_secs(90);

/// 端末へ届けるイベント。JSON は `{"kind": "...", ...}`。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DeviceEvent {
    /// お知らせ（リマインド・予定・定期タスクの結果など、Notifier を通る通知）。
    Notification {
        /// 通知の見出し。
        title: String,
        /// 本文（テキスト）。
        body: String,
        /// 配信元のエージェント（Bot）。
        #[serde(rename = "botId")]
        bot_id: String,
    },
    /// チャットの返信が届いた（アプリが前面にいないときに通知する）。
    ChatReply {
        /// 返信したエージェント（Bot）。
        #[serde(rename = "botId")]
        bot_id: String,
        /// 返信の先頭（通知に出す分）。
        preview: String,
    },
    /// 端末で実行してほしいこと。結果は `POST /api/client/device/commands/{id}` で返る。
    Command {
        /// コマンド ID（結果の宛先）。
        id: String,
        /// `getLocation` / `setAlarm` / `listAlarms` / `deleteAlarm`。
        name: String,
        /// コマンドの引数。
        params: Value,
    },
}

/// 連番付きのイベント（ポーリングの応答の要素）。
#[derive(Debug, Clone, Serialize)]
pub struct EventEnvelope {
    /// 利用者ごとの連番（端末のカーソル）。
    pub seq: u64,
    /// イベント本体。
    #[serde(flatten)]
    pub event: DeviceEvent,
}

/// `GET /api/client/device/events` の応答。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PollResponse {
    /// サーバープロセスの識別子。変わったら端末はカーソルを読み直す。
    pub boot_id: String,
    /// 次のポーリングで `after` に渡すカーソル。
    pub cursor: u64,
    /// `after` より後のイベント。
    pub events: Vec<EventEnvelope>,
}

/// 端末から返るコマンドの結果。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CommandResult {
    /// 成功したか。
    #[serde(default)]
    pub ok: bool,
    /// 成功時の結果。
    #[serde(default)]
    pub data: Value,
    /// 失敗時の理由（利用者向けの文言）。
    #[serde(default)]
    pub error: Option<String>,
}

/// コマンドが結果を返せなかった理由。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandError {
    /// 端末がつながっていない。
    Offline,
    /// 端末がその機能を許可していない（位置情報の共有がオフなど）。
    NotAllowed,
    /// 時間内に応答が無かった。
    Timeout,
    /// 端末で失敗した。
    Failed(String),
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Offline => f.write_str(
                "Android アプリが接続されていません（アプリの設定で「サーバーからの通知を受け取る」をオンにしてください）。",
            ),
            Self::NotAllowed => f.write_str("端末でこの機能が許可されていません。"),
            Self::Timeout => f.write_str("端末から時間内に応答がありませんでした。"),
            Self::Failed(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for CommandError {}

struct Stored {
    seq: u64,
    at: Instant,
    /// 宛先の端末（端末トークン ID）。`None` は利用者のすべての端末。
    device: Option<i64>,
    event: DeviceEvent,
}

struct Slot {
    last_seq: u64,
    events: VecDeque<Stored>,
    seq_tx: watch::Sender<u64>,
    active_polls: usize,
    last_poll: Option<Instant>,
    capabilities: HashSet<String>,
    /// FCM で起こせる端末（端末トークン ID → 許可している機能）。ポーリングしていなくても届けられる。
    push_devices: HashMap<i64, HashSet<String>>,
}

impl Slot {
    fn new() -> Self {
        let (seq_tx, _) = watch::channel(0);
        Self {
            last_seq: 0,
            events: VecDeque::new(),
            seq_tx,
            active_polls: 0,
            last_poll: None,
            capabilities: HashSet::new(),
            push_devices: HashMap::new(),
        }
    }

    fn push(&mut self, event: DeviceEvent) -> u64 {
        self.push_to(None, event)
    }

    fn push_to(&mut self, device: Option<i64>, event: DeviceEvent) -> u64 {
        self.last_seq += 1;
        let now = Instant::now();
        self.events.push_back(Stored {
            seq: self.last_seq,
            at: now,
            device,
            event,
        });
        while self.events.len() > MAX_EVENTS
            || self
                .events
                .front()
                .is_some_and(|e| now.duration_since(e.at) > EVENT_TTL)
        {
            self.events.pop_front();
        }
        self.seq_tx.send_replace(self.last_seq);
        self.last_seq
    }

    fn collect(&self, after: u64, device: Option<i64>) -> Vec<EventEnvelope> {
        let now = Instant::now();
        self.events
            .iter()
            .filter(|e| e.seq > after)
            .filter(|e| e.device.is_none() || e.device == device)
            .filter(|e| {
                !matches!(e.event, DeviceEvent::Command { .. })
                    || now.duration_since(e.at) <= COMMAND_TTL
            })
            .map(|e| EventEnvelope {
                seq: e.seq,
                event: e.event.clone(),
            })
            .collect()
    }

    fn is_online(&self) -> bool {
        !self.push_devices.is_empty()
            || self.active_polls > 0
            || self
                .last_poll
                .is_some_and(|at| at.elapsed() <= ONLINE_GRACE)
    }

    /// 端末がその機能を許可しているか（ポーリング中の端末か、FCM で起こせる端末のどれか）。
    fn allows(&self, capability: &str) -> bool {
        self.capabilities.contains(capability)
            || self
                .push_devices
                .values()
                .any(|caps| caps.contains(capability))
    }
}

/// イベントを積んだあとに端末を起こす処理（FCM の送信。利用者 ID と、宛先の端末トークン ID）。
pub type Waker = Box<dyn Fn(&str, Option<i64>) + Send + Sync>;

struct Pending {
    user_id: String,
    tx: oneshot::Sender<CommandResult>,
}

#[derive(Default)]
struct State {
    slots: HashMap<String, Slot>,
    pending: HashMap<String, Pending>,
}

/// 端末連携のハブ（[`DeviceHub::global`] で 1 プロセスに 1 つ）。
pub struct DeviceHub {
    boot_id: String,
    state: Mutex<State>,
    waker: OnceLock<Waker>,
}

impl Default for DeviceHub {
    fn default() -> Self {
        Self::new()
    }
}

/// ポーリング中であることを数える（接続が切れて future が捨てられても必ず戻す）。
struct PollGuard<'a> {
    hub: &'a DeviceHub,
    user_id: String,
}

impl Drop for PollGuard<'_> {
    fn drop(&mut self) {
        let mut st = self.hub.lock();
        if let Some(slot) = st.slots.get_mut(&self.user_id) {
            slot.active_polls = slot.active_polls.saturating_sub(1);
            slot.last_poll = Some(Instant::now());
        }
    }
}

impl DeviceHub {
    /// 新しいハブ（テスト用。本番は [`DeviceHub::global`]）。
    #[must_use]
    pub fn new() -> Self {
        Self {
            boot_id: random_hex(8),
            state: Mutex::new(State::default()),
            waker: OnceLock::new(),
        }
    }

    /// プロセスで共有するハブ。
    pub fn global() -> &'static Self {
        static HUB: OnceLock<DeviceHub> = OnceLock::new();
        HUB.get_or_init(Self::new)
    }

    /// このプロセスの識別子。
    #[must_use]
    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// イベントを積んだあとに端末を起こす処理（FCM）を設定する。最初の 1 回だけ有効。
    pub fn set_waker(&self, waker: Waker) {
        if self.waker.set(waker).is_err() {
            tracing::warn!("端末を起こす処理は設定済みです");
        }
    }

    /// 端末を起こす（FCM が設定されていなければ何もしない）。ロックを持たずに呼ぶこと。
    fn wake(&self, user_id: &str, device: Option<i64>) {
        if let Some(waker) = self.waker.get() {
            waker(user_id, device);
        }
    }

    /// FCM で起こせる端末として登録する（`capabilities` はその端末が許可している機能）。
    pub fn register_push_device(&self, user_id: &str, device: i64, capabilities: HashSet<String>) {
        let mut st = self.lock();
        st.slots
            .entry(user_id.to_owned())
            .or_insert_with(Slot::new)
            .push_devices
            .insert(device, capabilities);
    }

    /// FCM で起こせる端末から外す（ログアウト・通知をオフにした・トークンが無効になった）。
    pub fn unregister_push_device(&self, user_id: &str, device: i64) {
        if let Some(slot) = self.lock().slots.get_mut(user_id) {
            slot.push_devices.remove(&device);
        }
    }

    /// FCM で起こせる端末を `keep` に含まれるものだけにする（失効した端末を外す）。
    pub fn retain_push_devices(&self, user_id: &str, keep: &HashSet<i64>) {
        if let Some(slot) = self.lock().slots.get_mut(user_id) {
            slot.push_devices.retain(|id, _| keep.contains(id));
        }
    }

    /// 利用者の端末へイベントを積み、端末を起こす。返り値はその連番。
    pub fn publish(&self, user_id: &str, event: DeviceEvent) -> u64 {
        let seq = self
            .lock()
            .slots
            .entry(user_id.to_owned())
            .or_insert_with(Slot::new)
            .push(event);
        self.wake(user_id, None);
        seq
    }

    /// お知らせを積む（Notifier 経由の通知）。
    pub fn notify(&self, user_id: &str, bot_id: &str, title: &str, body: &str) {
        self.notify_device(user_id, None, bot_id, title, body);
    }

    /// お知らせを積む。`device` を指定するとその端末（端末トークン ID）だけに届く。
    pub fn notify_device(
        &self,
        user_id: &str,
        device: Option<i64>,
        bot_id: &str,
        title: &str,
        body: &str,
    ) {
        if body.trim().is_empty() {
            return;
        }
        self.lock()
            .slots
            .entry(user_id.to_owned())
            .or_insert_with(Slot::new)
            .push_to(
                device,
                DeviceEvent::Notification {
                    title: title.to_owned(),
                    body: truncate_chars(body.trim(), 2000),
                    bot_id: bot_id.to_owned(),
                },
            );
        self.wake(user_id, device);
    }

    /// チャットの返信が届いたことを積む。
    pub fn chat_reply(&self, user_id: &str, bot_id: &str, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.publish(
            user_id,
            DeviceEvent::ChatReply {
                bot_id: bot_id.to_owned(),
                preview: truncate_chars(text.trim(), 300),
            },
        );
    }

    /// 端末のロングポーリング。
    ///
    /// - `boot`/`after` が無い（初回）: 待たずに現在のカーソルを返す（過去のイベントは配らない）。
    /// - `boot` がこのプロセスと違う（サーバーが再起動した）: 再起動後のイベントをすべて返す。
    /// - それ以外: `after` より後のイベントが来るまで最長 `wait`（[`MAX_WAIT`] まで）待つ。
    ///
    /// `capabilities` は端末が許可している機能（`location`・`alarm` など）。
    pub async fn poll(
        &self,
        user_id: &str,
        boot: Option<&str>,
        after: Option<u64>,
        wait: Duration,
        capabilities: HashSet<String>,
    ) -> PollResponse {
        self.poll_device(user_id, None, boot, after, wait, capabilities)
            .await
    }

    /// [`Self::poll`] を端末（端末トークン ID）を名乗って行う。その端末宛てのイベントも受け取る。
    pub async fn poll_device(
        &self,
        user_id: &str,
        device: Option<i64>,
        boot: Option<&str>,
        after: Option<u64>,
        wait: Duration,
        capabilities: HashSet<String>,
    ) -> PollResponse {
        let deadline = tokio::time::Instant::now() + wait.min(MAX_WAIT);
        let (mut rx, after) = {
            let mut st = self.lock();
            let slot = st.slots.entry(user_id.to_owned()).or_insert_with(Slot::new);
            slot.capabilities = capabilities;
            slot.last_poll = Some(Instant::now());
            let after = match (boot, after) {
                (Some(b), Some(a)) if b == self.boot_id => a.min(slot.last_seq),
                (Some(_), Some(_)) => 0,
                _ => {
                    return PollResponse {
                        boot_id: self.boot_id.clone(),
                        cursor: slot.last_seq,
                        events: Vec::new(),
                    };
                }
            };
            slot.active_polls += 1;
            (slot.seq_tx.subscribe(), after)
        };
        let _guard = PollGuard {
            hub: self,
            user_id: user_id.to_owned(),
        };
        loop {
            let (events, cursor) = {
                let st = self.lock();
                st.slots.get(user_id).map_or((Vec::new(), after), |s| {
                    (s.collect(after, device), s.last_seq)
                })
            };
            if !events.is_empty() {
                return PollResponse {
                    boot_id: self.boot_id.clone(),
                    cursor,
                    events,
                };
            }
            match tokio::time::timeout_at(deadline, rx.changed()).await {
                Ok(Ok(())) => {}
                _ => {
                    return PollResponse {
                        boot_id: self.boot_id.clone(),
                        cursor,
                        events: Vec::new(),
                    };
                }
            }
        }
    }

    /// 利用者の端末がつながっているか。
    #[must_use]
    pub fn is_online(&self, user_id: &str) -> bool {
        self.lock().slots.get(user_id).is_some_and(Slot::is_online)
    }

    /// 端末へコマンドを送り、結果を待つ。
    ///
    /// # Errors
    /// 端末が未接続・機能が未許可・時間切れ・端末での失敗のとき [`CommandError`]。
    pub async fn request(
        &self,
        user_id: &str,
        capability: &str,
        name: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, CommandError> {
        let id = random_hex(16);
        let (tx, rx) = oneshot::channel();
        {
            let mut st = self.lock();
            let Some(slot) = st.slots.get_mut(user_id).filter(|s| s.is_online()) else {
                return Err(CommandError::Offline);
            };
            if !slot.allows(capability) {
                return Err(CommandError::NotAllowed);
            }
            slot.push(DeviceEvent::Command {
                id: id.clone(),
                name: name.to_owned(),
                params,
            });
            st.pending.insert(
                id.clone(),
                Pending {
                    user_id: user_id.to_owned(),
                    tx,
                },
            );
        }
        self.wake(user_id, None);
        let result = tokio::time::timeout(timeout, rx).await;
        self.lock().pending.remove(&id);
        match result {
            Ok(Ok(r)) if r.ok => Ok(r.data),
            Ok(Ok(r)) => Err(CommandError::Failed(
                r.error
                    .filter(|e| !e.trim().is_empty())
                    .unwrap_or_else(|| "端末で実行できませんでした。".to_owned()),
            )),
            Ok(Err(_)) | Err(_) => Err(CommandError::Timeout),
        }
    }

    /// 端末から返ったコマンドの結果を、待っている側へ渡す。宛先が無い（期限切れ・他人のコマンド）なら `false`。
    pub fn complete(&self, user_id: &str, id: &str, result: CommandResult) -> bool {
        let mut st = self.lock();
        if st.pending.get(id).is_none_or(|p| p.user_id != user_id) {
            return false;
        }
        st.pending
            .remove(id)
            .is_some_and(|p| p.tx.send(result).is_ok())
    }
}

/// 先頭から `max` 文字（超えたら末尾に「…」）。
fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

fn random_hex(len: usize) -> String {
    let mut buf = vec![0u8; len];
    if getrandom::getrandom(&mut buf).is_err() {
        // 乱数源が使えない環境の縮退（ID は推測されても他人の結果は受け付けない）。
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        return format!("{nanos:x}");
    }
    hex::encode(buf)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;

    fn caps(list: &[&str]) -> HashSet<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[tokio::test]
    async fn first_poll_returns_the_cursor_without_old_events() {
        let hub = DeviceHub::new();
        hub.notify("u", "b", "t", "古い");
        let r = hub
            .poll("u", None, None, Duration::from_secs(5), caps(&[]))
            .await;
        assert_eq!(r.cursor, 1);
        assert!(r.events.is_empty());
        assert_eq!(r.boot_id, hub.boot_id());
    }

    #[tokio::test]
    async fn poll_returns_buffered_events_after_the_cursor() {
        let hub = DeviceHub::new();
        hub.notify("u", "b", "t", "一");
        hub.notify("u", "b", "t", "二");
        hub.notify("other", "b", "t", "他人");
        let boot = hub.boot_id().to_owned();
        let r = hub
            .poll("u", Some(&boot), Some(1), Duration::from_secs(5), caps(&[]))
            .await;
        assert_eq!(r.cursor, 2);
        assert_eq!(r.events.len(), 1);
        assert_eq!(r.events[0].seq, 2);
        let json = serde_json::to_value(&r.events[0]).unwrap();
        assert_eq!(
            json,
            json!({"seq": 2, "kind": "notification", "title": "t", "body": "二", "botId": "b"})
        );
    }

    #[tokio::test]
    async fn a_new_boot_id_replays_everything_since_restart() {
        let hub = DeviceHub::new();
        hub.chat_reply("u", "b", "返信");
        let r = hub
            .poll(
                "u",
                Some("old"),
                Some(40),
                Duration::from_secs(5),
                caps(&[]),
            )
            .await;
        assert_eq!(r.events.len(), 1);
        assert_eq!(
            serde_json::to_value(&r.events[0]).unwrap(),
            json!({"seq": 1, "kind": "chatReply", "botId": "b", "preview": "返信"})
        );
    }

    #[tokio::test]
    async fn waiting_poll_wakes_up_on_publish_and_times_out_otherwise() {
        let hub = Arc::new(DeviceHub::new());
        let boot = hub.boot_id().to_owned();
        let empty = hub
            .poll(
                "u",
                Some(&boot),
                Some(0),
                Duration::from_millis(30),
                caps(&[]),
            )
            .await;
        assert!(empty.events.is_empty());
        assert_eq!(empty.cursor, 0);

        let waiter = {
            let hub = Arc::clone(&hub);
            let boot = boot.clone();
            tokio::spawn(async move {
                hub.poll("u", Some(&boot), Some(0), Duration::from_secs(5), caps(&[]))
                    .await
            })
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(hub.is_online("u"));
        hub.notify("u", "b", "t", "来た");
        let r = waiter.await.unwrap();
        assert_eq!(r.events.len(), 1);
    }

    #[tokio::test]
    async fn request_needs_an_online_device_with_the_capability() {
        let hub = DeviceHub::new();
        let err = hub
            .request(
                "u",
                "location",
                "getLocation",
                json!({}),
                Duration::from_millis(10),
            )
            .await
            .unwrap_err();
        assert_eq!(err, CommandError::Offline);

        hub.poll("u", None, None, Duration::ZERO, caps(&["alarm"]))
            .await;
        let err = hub
            .request(
                "u",
                "location",
                "getLocation",
                json!({}),
                Duration::from_millis(10),
            )
            .await
            .unwrap_err();
        assert_eq!(err, CommandError::NotAllowed);
    }

    #[tokio::test]
    async fn request_round_trips_through_the_device() {
        let hub = Arc::new(DeviceHub::new());
        let first = hub
            .poll("u", None, None, Duration::ZERO, caps(&["location"]))
            .await;
        let boot = first.boot_id.clone();
        let requester = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                hub.request(
                    "u",
                    "location",
                    "getLocation",
                    json!({}),
                    Duration::from_secs(5),
                )
                .await
            })
        };
        let polled = hub
            .poll(
                "u",
                Some(&boot),
                Some(first.cursor),
                Duration::from_secs(5),
                caps(&["location"]),
            )
            .await;
        let DeviceEvent::Command { id, name, .. } = &polled.events[0].event else {
            panic!("command expected");
        };
        assert_eq!(name, "getLocation");
        // 他人は結果を返せない。
        assert!(!hub.complete("other", id, CommandResult::default()));
        assert!(hub.complete(
            "u",
            id,
            CommandResult {
                ok: true,
                data: json!({"latitude": 35.0}),
                error: None,
            }
        ));
        assert_eq!(requester.await.unwrap().unwrap(), json!({"latitude": 35.0}));
        // 2 回目は宛先が無い。
        assert!(!hub.complete("u", id, CommandResult::default()));
    }

    #[tokio::test]
    async fn failed_and_unanswered_commands_are_errors() {
        let hub = Arc::new(DeviceHub::new());
        hub.poll("u", None, None, Duration::ZERO, caps(&["alarm"]))
            .await;
        let err = hub
            .request(
                "u",
                "alarm",
                "setAlarm",
                json!({}),
                Duration::from_millis(20),
            )
            .await
            .unwrap_err();
        assert_eq!(err, CommandError::Timeout);
        assert!(hub.lock().pending.is_empty());

        let requester = {
            let hub = Arc::clone(&hub);
            tokio::spawn(async move {
                hub.request("u", "alarm", "setAlarm", json!({}), Duration::from_secs(5))
                    .await
            })
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        let id = hub.lock().pending.keys().next().cloned().unwrap();
        hub.complete(
            "u",
            &id,
            CommandResult {
                ok: false,
                data: Value::Null,
                error: Some("時刻が不正です".to_owned()),
            },
        );
        assert_eq!(
            requester.await.unwrap().unwrap_err(),
            CommandError::Failed("時刻が不正です".to_owned())
        );
    }

    #[test]
    fn buffer_is_bounded() {
        let hub = DeviceHub::new();
        for i in 0..(MAX_EVENTS + 10) {
            hub.notify("u", "b", "t", &i.to_string());
        }
        let st = hub.lock();
        let slot = &st.slots["u"];
        assert_eq!(slot.events.len(), MAX_EVENTS);
        assert_eq!(slot.events.front().unwrap().seq, 11);
    }

    #[test]
    fn long_text_is_truncated() {
        assert_eq!(truncate_chars("あいうえお", 3), "あいう…");
        assert_eq!(truncate_chars("あい", 3), "あい");
    }

    #[tokio::test]
    async fn device_notification_reaches_only_that_device() {
        let hub = DeviceHub::new();
        let boot = hub.boot_id().to_owned();
        hub.notify_device("u", Some(1), "b", "t", "端末 1 だけ");
        hub.notify("u", "b", "t", "全端末");
        let one = hub
            .poll_device(
                "u",
                Some(1),
                Some(&boot),
                Some(0),
                Duration::ZERO,
                caps(&[]),
            )
            .await;
        let two = hub
            .poll_device(
                "u",
                Some(2),
                Some(&boot),
                Some(0),
                Duration::ZERO,
                caps(&[]),
            )
            .await;
        assert_eq!(one.events.len(), 2);
        assert_eq!(two.events.len(), 1);
        assert_eq!(two.events[0].seq, 2);
    }

    /// FCM で起こせる端末は、ポーリングしていなくてもコマンドを受け付け、積んだら起こされる。
    #[tokio::test]
    async fn push_devices_are_online_and_get_woken() {
        let hub = Arc::new(DeviceHub::new());
        type Woken = Vec<(String, Option<i64>)>;
        let woken: Arc<Mutex<Woken>> = Arc::default();
        {
            let woken = Arc::clone(&woken);
            hub.set_waker(Box::new(move |user, device| {
                woken.lock().unwrap().push((user.to_owned(), device));
            }));
        }
        hub.register_push_device("u", 7, caps(&["alarm"]));
        assert!(hub.is_online("u"));

        let err = hub
            .request(
                "u",
                "location",
                "getLocation",
                json!({}),
                Duration::from_millis(10),
            )
            .await
            .unwrap_err();
        assert_eq!(err, CommandError::NotAllowed);
        let err = hub
            .request(
                "u",
                "alarm",
                "listAlarms",
                json!({}),
                Duration::from_millis(10),
            )
            .await
            .unwrap_err();
        assert_eq!(err, CommandError::Timeout, "起こしたが応答が無かった");

        hub.notify_device("u", Some(7), "b", "t", "本文");
        hub.chat_reply("u", "b", "返信");
        assert_eq!(
            *woken.lock().unwrap(),
            vec![
                ("u".to_owned(), None),
                ("u".to_owned(), Some(7)),
                ("u".to_owned(), None),
            ]
        );

        hub.retain_push_devices("u", &HashSet::new());
        assert!(!hub.is_online("u"));
        hub.register_push_device("u", 7, caps(&["alarm"]));
        hub.unregister_push_device("u", 7);
        assert!(!hub.is_online("u"));
    }
}
