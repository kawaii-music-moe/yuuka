//! yuuka-device — 端末（Android アプリ）連携。
//!
//! サーバーから端末へ通知・チャットの返信・コマンド（位置情報の取得・アラームの登録）を届ける。
//! イベントはハブ（[`hub`]）に積み、FCM（Google Play 開発者サービス・[`push`]）で端末を起こして、
//! 起きたアプリに `GET /api/client/device/events` で取りに来てもらう。通知の本文やコマンドは FCM を通さない。
//!
//! - [`hub::DeviceHub`] — 利用者ごとのイベントのバッファと、コマンドの往復（プロセス内メモリのみ）。
//! - [`push`] — FCM で端末を起こす（`FCM_*` が設定されているときだけ）。
//! - [`routes::routes`] — `/api/client/device/*`（Bearer のみ）。
//! - [`web_push`] — PWA へのプッシュ通知（Web Push）と、その登録・設定の API（`/api/me/push-*`）。
//! - [`tools::tools`] — エージェント用ツール（`getDeviceLocation` / `setDeviceAlarm` など）。
//!
//! DAG: `device → web, core`。通知（yuuka-services）とチャット（yuuka-client-api）は
//! [`hub::DeviceHub::global`] へ積むだけで、端末の有無を気にしない。

pub mod hub;
pub mod push;
pub mod routes;
pub mod token;
pub mod tools;
pub mod web_push;

pub use hub::{CommandError, CommandResult, DeviceEvent, DeviceHub};
pub use routes::routes;
pub use tools::tools;
