//! yuuka-device — 端末（Android アプリ）連携。
//!
//! FCM を使わず、アプリがサーバーへつなぎっぱなしにするロングポーリング（[`hub`]）で、サーバーから
//! 端末へ通知・チャットの返信・コマンド（位置情報の取得・アラームの登録）を届ける。
//!
//! - [`hub::DeviceHub`] — 利用者ごとのイベントのバッファと、コマンドの往復（プロセス内メモリのみ）。
//! - [`routes::routes`] — `/api/client/device/*`（Bearer のみ）。
//! - [`tools::tools`] — エージェント用ツール（`getDeviceLocation` / `setDeviceAlarm` など）。
//!
//! DAG: `device → web, core`。通知（yuuka-services）とチャット（yuuka-client-api）は
//! [`hub::DeviceHub::global`] へ積むだけで、端末の有無を気にしない。

pub mod hub;
pub mod routes;
pub mod token;
pub mod tools;

pub use hub::{CommandError, CommandResult, DeviceEvent, DeviceHub};
pub use routes::routes;
pub use tools::tools;
