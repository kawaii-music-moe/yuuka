//! 端末（Android アプリ）を操作するエージェント用ツール。
//!
//! いずれも [`DeviceHub::request`] で端末へコマンドを送り、端末の結果をそのまま返す。端末が未接続・
//! 機能が未許可なら `{success:false, message}` を返す（エージェントは利用者へそのまま伝えられる）。
//!
//! - `getDeviceLocation`: 端末の現在地（位置情報の共有を許可している場合だけ）。
//! - `setDeviceAlarm` / `listDeviceAlarms` / `deleteDeviceAlarm`: 端末のアラーム。

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Map, Value};
use yuuka_core::tool::FunctionDeclaration;
use yuuka_core::{Tool, ToolContext, ToolError, ToolName, ToolOutcome};

use crate::hub::DeviceHub;

/// 位置情報の取得を待つ時間（端末側は 20 秒で測位を打ち切る）。
const LOCATION_TIMEOUT: Duration = Duration::from_secs(30);
/// アラーム操作を待つ時間。
const ALARM_TIMEOUT: Duration = Duration::from_secs(15);

/// 端末の機能名（端末がポーリングの `caps` で申告する）。
const CAP_LOCATION: &str = "location";
const CAP_ALARM: &str = "alarm";

/// 端末連携のツール一式。
///
/// # Errors
/// ツール名が制約に反する場合 [`ToolError`]（定数なので通常発生しない）。
pub fn tools() -> Result<Vec<Arc<dyn Tool>>, ToolError> {
    Ok(vec![
        Arc::new(DeviceTool::new("getDeviceLocation", Kind::Location)?),
        Arc::new(DeviceTool::new("setDeviceAlarm", Kind::SetAlarm)?),
        Arc::new(DeviceTool::new("listDeviceAlarms", Kind::ListAlarms)?),
        Arc::new(DeviceTool::new("deleteDeviceAlarm", Kind::DeleteAlarm)?),
    ])
}

#[derive(Debug, Clone, Copy)]
enum Kind {
    Location,
    SetAlarm,
    ListAlarms,
    DeleteAlarm,
}

struct DeviceTool {
    name: ToolName,
    kind: Kind,
}

impl DeviceTool {
    fn new(name: &str, kind: Kind) -> Result<Self, ToolError> {
        Ok(Self {
            name: ToolName::checked(name.to_owned())?,
            kind,
        })
    }
}

fn fail(message: impl Into<String>) -> ToolOutcome {
    ToolOutcome::from_payload(json!({ "success": false, "message": message.into() }))
}

fn success(message: &str, data: Value) -> ToolOutcome {
    let mut obj = Map::new();
    obj.insert("success".to_owned(), Value::Bool(true));
    obj.insert("message".to_owned(), Value::String(message.to_owned()));
    match data {
        Value::Object(map) => obj.extend(map),
        Value::Null => {}
        other => {
            obj.insert("data".to_owned(), other);
        }
    }
    ToolOutcome::from_payload(Value::Object(obj))
}

/// `HH:MM`（`H:MM` も可）を (時, 分) に。
fn parse_time(raw: &str) -> Option<(u8, u8)> {
    let (h, m) = raw.trim().split_once(':')?;
    let hour: u8 = h.trim().parse().ok()?;
    let minute: u8 = m.trim().parse().ok()?;
    (hour < 24 && minute < 60 && m.trim().len() == 2).then_some((hour, minute))
}

/// `YYYY-MM-DD` の形だけを確かめる（暦の妥当性は端末が確かめる）。
fn is_date(raw: &str) -> bool {
    let parts: Vec<&str> = raw.split('-').collect();
    matches!(parts.as_slice(), [y, m, d]
        if y.len() == 4 && m.len() == 2 && d.len() == 2
            && [y, m, d].iter().all(|p| p.chars().all(|c| c.is_ascii_digit())))
}

/// `repeat_days`（1=月 … 7=日）を検証して並べる。
fn parse_days(value: Option<&Value>) -> Result<Vec<u8>, String> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err("repeat_days は 1（月）〜7（日）の配列で指定してください。".to_owned());
    };
    let mut days = Vec::new();
    for item in items {
        let day = item
            .as_u64()
            .or_else(|| item.as_str().and_then(|s| s.trim().parse().ok()))
            .filter(|d| (1..=7).contains(d))
            .ok_or_else(|| "repeat_days は 1（月）〜7（日）の数で指定してください。".to_owned())?;
        let day = u8::try_from(day).map_err(|_| "repeat_days が不正です。".to_owned())?;
        if !days.contains(&day) {
            days.push(day);
        }
    }
    days.sort_unstable();
    Ok(days)
}

/// `setDeviceAlarm` の引数を端末へ渡す形に。
fn alarm_params(args: &Value) -> Result<Value, String> {
    let time = args.get("time").and_then(Value::as_str).unwrap_or_default();
    let (hour, minute) =
        parse_time(time).ok_or_else(|| format!("time は HH:MM で指定してください: {time}"))?;
    let date = args
        .get("date")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(date) = date {
        if !is_date(date) {
            return Err(format!("date は YYYY-MM-DD で指定してください: {date}"));
        }
    }
    let days = parse_days(args.get("repeat_days"))?;
    if date.is_some() && !days.is_empty() {
        return Err("date と repeat_days は同時に指定できません。".to_owned());
    }
    let label: String = args
        .get("label")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .chars()
        .take(60)
        .collect();
    Ok(json!({
        "hour": hour,
        "minute": minute,
        "date": date,
        "days": days,
        "label": label,
    }))
}

#[async_trait]
impl Tool for DeviceTool {
    fn declaration(&self) -> FunctionDeclaration {
        let (description, parameters) = match self.kind {
            Kind::Location => (
                "利用者のスマートフォン（Android アプリ）から現在地を取得する。道案内・近くの店・天気など、\
                 現在地が必要なときだけ使う。利用者がアプリで位置情報の共有を許可していないと失敗する。\
                 結果は緯度・経度・精度（メートル）・取得時刻・住所（取れた場合）。",
                json!({ "type": "object", "properties": {} }),
            ),
            Kind::SetAlarm => (
                "利用者のスマートフォン（Android アプリ）にアラームを登録する（「7 時に起こして」など）。\
                 date も repeat_days も無ければ、次にその時刻が来たときに 1 回鳴る。",
                json!({
                    "type": "object",
                    "properties": {
                        "time": { "type": "string", "description": "鳴らす時刻（24 時間制 HH:MM・端末の現地時刻）" },
                        "date": { "type": "string", "description": "1 回だけ鳴らす日（YYYY-MM-DD）。省略時は次のその時刻" },
                        "repeat_days": {
                            "type": "array",
                            "items": { "type": "integer" },
                            "description": "毎週繰り返す曜日（1=月 … 7=日）。date とは併用しない"
                        },
                        "label": { "type": "string", "description": "アラームの名前（任意）" }
                    },
                    "required": ["time"]
                }),
            ),
            Kind::ListAlarms => (
                "利用者のスマートフォン（Android アプリ）に登録されているアラームの一覧を取得する。",
                json!({ "type": "object", "properties": {} }),
            ),
            Kind::DeleteAlarm => (
                "利用者のスマートフォン（Android アプリ）のアラームを削除する。alarm_id は listDeviceAlarms で確かめる。",
                json!({
                    "type": "object",
                    "properties": {
                        "alarm_id": { "type": "integer", "description": "削除するアラームの ID" }
                    },
                    "required": ["alarm_id"]
                }),
            ),
        };
        FunctionDeclaration {
            name: self.name.clone(),
            description: description.to_owned(),
            parameters_json_schema: parameters,
            requires_confirmation: false,
        }
    }

    async fn call(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutcome, ToolError> {
        let hub = DeviceHub::global();
        let user = ctx.user_id.as_str();
        let (capability, command, params, timeout, done) = match self.kind {
            Kind::Location => (
                CAP_LOCATION,
                "getLocation",
                json!({}),
                LOCATION_TIMEOUT,
                "現在地を取得しました。",
            ),
            Kind::SetAlarm => match alarm_params(&args) {
                Ok(params) => (
                    CAP_ALARM,
                    "setAlarm",
                    params,
                    ALARM_TIMEOUT,
                    "アラームを登録しました。",
                ),
                Err(message) => return Ok(fail(message)),
            },
            Kind::ListAlarms => (
                CAP_ALARM,
                "listAlarms",
                json!({}),
                ALARM_TIMEOUT,
                "アラームの一覧です。",
            ),
            Kind::DeleteAlarm => {
                let Some(id) = args.get("alarm_id").and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
                }) else {
                    return Ok(fail("alarm_id を指定してください。"));
                };
                (
                    CAP_ALARM,
                    "deleteAlarm",
                    json!({ "id": id }),
                    ALARM_TIMEOUT,
                    "アラームを削除しました。",
                )
            }
        };
        match hub.request(user, capability, command, params, timeout).await {
            Ok(data) => Ok(success(done, data)),
            Err(crate::hub::CommandError::NotAllowed) => Ok(fail(match self.kind {
                Kind::Location => {
                    "利用者が位置情報の共有を許可していません（Android アプリの設定 → 位置情報の共有）。"
                }
                _ => "この端末のアプリはアラームに対応していません（アプリを更新してください）。",
            })),
            Err(e) => Ok(fail(e.to_string())),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn time_must_be_hh_mm() {
        assert_eq!(parse_time("07:05"), Some((7, 5)));
        assert_eq!(parse_time("7:30"), Some((7, 30)));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time("7:5"), None);
        assert_eq!(parse_time("7時"), None);
    }

    #[test]
    fn alarm_params_are_validated() {
        let p = alarm_params(&json!({"time": "6:45", "repeat_days": [5, 1, 1], "label": " 起床 "}))
            .unwrap();
        assert_eq!(
            p,
            json!({"hour": 6, "minute": 45, "date": null, "days": [1, 5], "label": "起床"})
        );
        let p = alarm_params(&json!({"time": "23:00", "date": "2026-12-24"})).unwrap();
        assert_eq!(p["date"], json!("2026-12-24"));
        assert!(alarm_params(&json!({"time": "23:00", "date": "12/24"})).is_err());
        assert!(alarm_params(&json!({"time": "23:00", "repeat_days": [0]})).is_err());
        assert!(
            alarm_params(&json!({"time": "23:00", "date": "2026-12-24", "repeat_days": [1]}))
                .is_err()
        );
        assert!(alarm_params(&json!({})).is_err());
    }

    #[tokio::test]
    async fn offline_device_is_reported_as_failure() {
        let tool = DeviceTool::new("getDeviceLocation", Kind::Location).unwrap();
        let ctx = ToolContext::new(
            yuuka_core::BotId::new("b"),
            yuuka_core::UserId::new("device-tools-offline-user"),
        );
        let outcome = tool.call(&ctx, json!({})).await.unwrap();
        assert_eq!(outcome.payload["success"], json!(false));
    }
}
