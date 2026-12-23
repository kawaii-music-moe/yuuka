//! 利用者ごとの件数の上限（[`Limits`]）を、書き込みと同じトランザクションの中で確かめる。
//!
//! 数え方はここだけに置く: 利用者 × 全 Bot の合計（Bot ごとに分けると Bot を増やして回避できる）。

use rusqlite::Connection;
use yuuka_core::{DbError, LimitedItem, Limits};

use crate::map_sqlite;

/// 利用者がいま持っている件数。
///
/// # Errors
/// SQL の失敗時 [`DbError`]。
pub fn count(conn: &Connection, item: LimitedItem, user_id: &str) -> Result<u32, DbError> {
    let sql = match item {
        // `system_default` は管理者の設定保存で作られる行で、利用者が作った Bot ではない。
        LimitedItem::Bot => {
            "SELECT COUNT(*) FROM bots WHERE user_id = ?1 AND id != 'system_default'"
        }
        LimitedItem::Webhook => "SELECT COUNT(*) FROM webhook_endpoints WHERE user_id = ?1",
        LimitedItem::PlaybookSchedule => {
            "SELECT COUNT(*) FROM playbook_schedules WHERE user_id = ?1"
        }
        LimitedItem::Reminder => {
            "SELECT COUNT(*) FROM reminders WHERE user_id = ?1 AND status = 'pending'"
        }
        LimitedItem::Persona => "SELECT COUNT(*) FROM personas WHERE owner_id = ?1",
    };
    conn.query_row(sql, [user_id], |r| r.get(0))
        .map_err(map_sqlite)
}

/// もう 1 件作れるか確かめる。作成の INSERT と同じトランザクションで、INSERT の前に呼ぶ。
///
/// # Errors
/// 上限に達しているとき [`DbError::LimitReached`]、SQL の失敗時 [`DbError`]。
pub fn ensure_can_add(
    conn: &Connection,
    limits: &Limits,
    item: LimitedItem,
    user_id: &str,
) -> Result<(), DbError> {
    match limits.max(item) {
        Some(max) if count(conn, item, user_id)? >= max => Err(reached(item, max)),
        _ => Ok(()),
    }
}

/// まとめて取り込む処理の前に控える件数（制限のある種類だけ数える）。
#[derive(Debug)]
pub struct CountsBefore(Vec<(LimitedItem, u32, u32)>);

impl CountsBefore {
    /// 取り込み前の件数を控える。
    ///
    /// # Errors
    /// SQL の失敗時 [`DbError`]。
    pub fn take(conn: &Connection, limits: &Limits, user_id: &str) -> Result<Self, DbError> {
        let mut counts = Vec::new();
        for item in LimitedItem::ALL {
            if let Some(max) = limits.max(item) {
                counts.push((item, max, count(conn, item, user_id)?));
            }
        }
        Ok(Self(counts))
    }

    /// 取り込みで増えた種類が上限を超えていないか確かめる（増えていない種類は、もともと超えていても通す）。
    ///
    /// # Errors
    /// 超えたとき [`DbError::LimitReached`]（呼び出し側はトランザクションごと取り消す）、SQL の失敗時 [`DbError`]。
    pub fn ensure_within(&self, conn: &Connection, user_id: &str) -> Result<(), DbError> {
        for &(item, max, before) in &self.0 {
            let now = count(conn, item, user_id)?;
            if now > before && now > max {
                return Err(reached(item, max));
            }
        }
        Ok(())
    }
}

fn reached(item: LimitedItem, max: u32) -> DbError {
    DbError::LimitReached(format!("{}は {max} 件までです。", item.label()))
}
