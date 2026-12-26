//! メール機能のデータアクセス。
//!
//! 行はすべて利用者 × Bot に属し、[`UserScope`] を渡した範囲だけを読み書きする。全利用者をまたぐのは
//! 定期処理の対象の一覧（[`list_targets`]）と後始末だけで、[`CrossUserAccess`] を要る形にしている。
//!
//! 状態を進める更新は、いまの状態を `WHERE` で確かめてから行う（同じ処理が 2 度走っても進みすぎない）。

use rusqlite::{params, Row, Transaction};
use yuuka_core::{CrossUserAccess, DbError, UserScope};
use yuuka_db::{execute_changed, map_sqlite, query_all, query_opt, scope_keys};
use yuuka_google::gmail::GmailMessageRef;
use yuuka_web::Db;

use crate::analysis::Analysis;
use crate::mime::ParsedMail;
use crate::model::{MailSettings, MailTarget, StoredMail, SyncState, SyncStatus};
use crate::rules::{Effect, MatchType, Rule, RuleSpec, MAX_RULES};

// ─── 設定 ───────────────────────────────────────────────────────────────────

const SETTINGS_COLUMNS: &str =
    "enabled, consented_at, digest_cron, urgent_enabled, retention_days, digest_from";

fn settings_from_row(row: &Row<'_>, at: usize) -> rusqlite::Result<MailSettings> {
    Ok(MailSettings {
        enabled: row.get::<_, i64>(at)? != 0,
        consented_at: row.get(at + 1)?,
        digest_cron: row.get(at + 2)?,
        urgent_enabled: row.get::<_, i64>(at + 3)? != 0,
        retention_days: row.get(at + 4)?,
        digest_from: row.get(at + 5)?,
    })
}

/// 設定を返す（まだ設定していなければ `None`）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn get_settings(db: &Db, scope: &UserScope) -> Result<Option<MailSettings>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_opt(
                conn,
                &format!(
                    "SELECT {SETTINGS_COLUMNS} FROM mail_settings \
                     WHERE user_id = ?1 AND bot_id = ?2"
                ),
                params![u, b],
                |r| settings_from_row(r, 0),
            )
        })
        .await
}

/// 設定を保存する（無ければ作る）。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn save_settings(
    db: &Db,
    scope: &UserScope,
    settings: MailSettings,
) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .execute(move |conn| {
            conn.execute(
                "INSERT INTO mail_settings \
                   (user_id, bot_id, enabled, consented_at, digest_cron, urgent_enabled, \
                    retention_days, digest_from) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
                 ON CONFLICT(user_id, bot_id) DO UPDATE SET \
                   enabled = excluded.enabled, consented_at = excluded.consented_at, \
                   digest_cron = excluded.digest_cron, urgent_enabled = excluded.urgent_enabled, \
                   retention_days = excluded.retention_days, digest_from = excluded.digest_from, \
                   updated_at = datetime('now', 'localtime')",
                params![
                    u,
                    b,
                    i64::from(settings.enabled),
                    settings.consented_at,
                    settings.digest_cron,
                    i64::from(settings.urgent_enabled),
                    settings.retention_days,
                    settings.digest_from,
                ],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 有効にしている利用者 × Bot を**全利用者横断**で返す（定期処理用）。Bot の共有を解かれるなどして
/// 本人がその Bot を使えなくなっていれば含めない。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn list_targets(db: &Db, _cross: CrossUserAccess) -> Result<Vec<MailTarget>, DbError> {
    db.read
        .read(move |conn| {
            query_all(
                conn,
                &format!(
                    "SELECT m.user_id, m.bot_id, {SETTINGS_COLUMNS} FROM mail_settings m \
                     JOIN bots b ON b.id = m.bot_id \
                     WHERE m.enabled = 1 AND m.consented_at IS NOT NULL \
                       AND (b.user_id = m.user_id OR EXISTS ( \
                             SELECT 1 FROM bot_shares s WHERE s.bot_id = m.bot_id \
                               AND s.shared_user_id = m.user_id AND s.status = 'active')) \
                     ORDER BY m.user_id, m.bot_id"
                ),
                [],
                |r| {
                    Ok(MailTarget {
                        user_id: r.get(0)?,
                        bot_id: r.get(1)?,
                        settings: settings_from_row(r, 2)?,
                    })
                },
            )
        })
        .await
}

/// 保存日数を過ぎたメールと、どのメールからも参照されなくなった古い通知の記録を消す（**全利用者横断**）。
/// 機能を止めている利用者の分も消す。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn purge_expired(
    db: &Db,
    _cross: CrossUserAccess,
    now: String,
) -> Result<usize, DbError> {
    db.writer
        .transaction(move |tx| {
            let deleted = tx
                .execute(
                    "DELETE FROM mail_messages WHERE id IN ( \
                       SELECT m.id FROM mail_messages m \
                       JOIN mail_settings s ON s.user_id = m.user_id AND s.bot_id = m.bot_id \
                       WHERE m.created_at < datetime(?1, '-' || s.retention_days || ' days'))",
                    params![now],
                )
                .map_err(map_sqlite)?;
            tx.execute(
                "DELETE FROM mail_deliveries WHERE created_at < datetime(?1, '-30 days') \
                   AND NOT EXISTS (SELECT 1 FROM mail_messages m \
                         WHERE m.digest_delivery_id = mail_deliveries.id) \
                   AND NOT EXISTS (SELECT 1 FROM mail_messages m \
                         WHERE m.urgent_delivery_id = mail_deliveries.id)",
                params![now],
            )
            .map_err(map_sqlite)?;
            Ok(deleted)
        })
        .await
}

/// 保存したメールと通知の記録をすべて消す（設定・ルール・同期の位置は残す）。消した件数を返す。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn delete_all_mail(db: &Db, scope: &UserScope) -> Result<usize, DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .transaction(move |tx| {
            let deleted = tx
                .execute(
                    "DELETE FROM mail_messages WHERE user_id = ?1 AND bot_id = ?2",
                    params![u, b],
                )
                .map_err(map_sqlite)?;
            tx.execute(
                "DELETE FROM mail_deliveries WHERE user_id = ?1 AND bot_id = ?2",
                params![u, b],
            )
            .map_err(map_sqlite)?;
            Ok(deleted)
        })
        .await
}

// ─── 同期の状態 ─────────────────────────────────────────────────────────────

/// 同期の状態を返す。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn get_sync_state(db: &Db, scope: &UserScope) -> Result<Option<SyncState>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_opt(
                conn,
                "SELECT account_id, history_id, status, failures, last_error, last_synced_at, \
                        next_sync_at \
                 FROM mail_sync_states WHERE user_id = ?1 AND bot_id = ?2",
                params![u, b],
                |r| {
                    Ok(SyncState {
                        account_id: r.get(0)?,
                        history_id: r.get(1)?,
                        status: SyncStatus::from_key(&r.get::<_, String>(2)?),
                        failures: r.get(3)?,
                        last_error: r.get(4)?,
                        last_synced_at: r.get(5)?,
                        next_sync_at: r.get(6)?,
                    })
                },
            )
        })
        .await
}

/// 同期の状態をやり直す（使うアカウントが変わった・初めて使う・止めていた機能を入れ直した）。
/// 次の同期で現在の位置を起点にする。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn reset_sync_state(db: &Db, scope: &UserScope, account_id: i64) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .execute(move |conn| {
            conn.execute(
                "INSERT INTO mail_sync_states (user_id, bot_id, account_id) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(user_id, bot_id) DO UPDATE SET \
                   account_id = excluded.account_id, history_id = NULL, status = 'active', \
                   failures = 0, last_error = NULL, last_synced_at = NULL, next_sync_at = NULL, \
                   updated_at = datetime('now', 'localtime')",
                params![u, b, account_id],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 同期の状態を消す（機能を止めたとき。入れ直したら、その時点からのメールを扱う）。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn clear_sync_state(db: &Db, scope: &UserScope) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .execute(move |conn| {
            conn.execute(
                "DELETE FROM mail_sync_states WHERE user_id = ?1 AND bot_id = ?2",
                params![u, b],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 届いたメールの ID を記録する（既にあるものは何もしない）。増えた件数を返す。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn insert_refs(
    db: &Db,
    scope: &UserScope,
    account_id: i64,
    refs: Vec<GmailMessageRef>,
) -> Result<usize, DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .transaction(move |tx| {
            let mut added = 0;
            for r in &refs {
                added += tx
                    .execute(
                        "INSERT OR IGNORE INTO mail_messages \
                           (user_id, bot_id, account_id, provider_message_id, thread_id) \
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![u, b, account_id, r.id, r.thread_id],
                    )
                    .map_err(map_sqlite)?;
            }
            Ok(added)
        })
        .await
}

/// 同期が終わった位置と時刻を保存する。`note` は、続けられたが利用者に伝えたいこと。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn finish_sync(
    db: &Db,
    scope: &UserScope,
    account_id: i64,
    history_id: String,
    synced_at: String,
    next_sync_at: String,
    note: Option<String>,
) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .execute(move |conn| {
            conn.execute(
                "UPDATE mail_sync_states SET history_id = ?4, status = 'active', failures = 0, \
                   last_error = ?7, last_synced_at = ?5, next_sync_at = ?6, \
                   updated_at = datetime('now', 'localtime') \
                 WHERE user_id = ?1 AND bot_id = ?2 AND account_id = ?3",
                params![u, b, account_id, history_id, synced_at, next_sync_at, note],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 同期の失敗を保存する（位置は変えない）。Gmail の許可が無い状態へ**変わった**ときだけ、お願いの
/// 通知を 1 件予定する。Google の連携が切れたことは、アカウントごとの通知（`yuuka_google::reauth`）が知らせる。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn fail_sync(
    db: &Db,
    scope: &UserScope,
    status: SyncStatus,
    error: String,
    now: String,
    next_sync_at: String,
) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .transaction(move |tx| {
            let before: Option<String> = query_opt(
                tx,
                "SELECT status FROM mail_sync_states WHERE user_id = ?1 AND bot_id = ?2",
                params![u, b],
                |r| r.get(0),
            )?;
            let Some(before) = before else {
                return Ok(());
            };
            tx.execute(
                "UPDATE mail_sync_states SET status = ?3, failures = failures + 1, \
                   last_error = ?4, next_sync_at = ?5, updated_at = datetime('now', 'localtime') \
                 WHERE user_id = ?1 AND bot_id = ?2",
                params![u, b, status.key(), error, next_sync_at],
            )
            .map_err(map_sqlite)?;
            if status == SyncStatus::NotGranted && !SyncStatus::from_key(&before).needs_user() {
                insert_delivery(tx, &u, &b, "reauth", &format!("reauth:{now}"), 0)?;
            }
            Ok(())
        })
        .await
}

// ─── ルール ─────────────────────────────────────────────────────────────────

fn rule_from_row(row: &Row<'_>) -> rusqlite::Result<Rule> {
    let conditions: String = row.get(7)?;
    Ok(Rule {
        id: row.get(0)?,
        version: row.get(1)?,
        spec: RuleSpec {
            name: row.get(2)?,
            enabled: row.get::<_, i64>(3)? != 0,
            priority: row.get(4)?,
            effect: if row.get::<_, String>(5)? == Effect::Process.key() {
                Effect::Process
            } else {
                Effect::SkipAi
            },
            match_type: if row.get::<_, String>(6)? == MatchType::Any.key() {
                MatchType::Any
            } else {
                MatchType::All
            },
            // 読めない条件は空にする。条件が空のルールは何にも一致しない（除外しすぎない側に倒す）。
            conditions: serde_json::from_str(&conditions).unwrap_or_default(),
        },
    })
}

/// ルールを、当てる順に返す。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn list_rules(db: &Db, scope: &UserScope) -> Result<Vec<Rule>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_all(
                conn,
                "SELECT id, version, name, enabled, priority, effect, match_type, conditions \
                 FROM mail_rules WHERE user_id = ?1 AND bot_id = ?2 ORDER BY priority, id",
                params![u, b],
                rule_from_row,
            )
        })
        .await
}

/// ルールの保存の結果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveRule {
    Saved(i64),
    LimitReached,
    NotFound,
}

/// ルールを保存する。`id` があればその行を置き換えて版を上げ、無ければ足す。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn save_rule(
    db: &Db,
    scope: &UserScope,
    id: Option<i64>,
    spec: RuleSpec,
) -> Result<SaveRule, DbError> {
    let (u, b) = scope_keys(scope);
    let conditions = serde_json::to_string(&spec.conditions)
        .map_err(|e| DbError::Operation(format!("rule conditions: {e}")))?;
    db.writer
        .transaction(move |tx| {
            if let Some(id) = id {
                let changed = execute_changed(
                    tx,
                    "UPDATE mail_rules SET name = ?4, enabled = ?5, priority = ?6, effect = ?7, \
                       match_type = ?8, conditions = ?9, version = version + 1, \
                       updated_at = datetime('now', 'localtime') \
                     WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3",
                    params![
                        id,
                        u,
                        b,
                        spec.name,
                        i64::from(spec.enabled),
                        spec.priority,
                        spec.effect.key(),
                        spec.match_type.key(),
                        conditions,
                    ],
                )?;
                return Ok(if changed {
                    SaveRule::Saved(id)
                } else {
                    SaveRule::NotFound
                });
            }
            let count: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM mail_rules WHERE user_id = ?1 AND bot_id = ?2",
                    params![u, b],
                    |r| r.get(0),
                )
                .map_err(map_sqlite)?;
            if usize::try_from(count).unwrap_or(usize::MAX) >= MAX_RULES {
                return Ok(SaveRule::LimitReached);
            }
            ensure_settings(tx, &u, &b)?;
            tx.execute(
                "INSERT INTO mail_rules \
                   (user_id, bot_id, name, enabled, priority, effect, match_type, conditions) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    u,
                    b,
                    spec.name,
                    i64::from(spec.enabled),
                    spec.priority,
                    spec.effect.key(),
                    spec.match_type.key(),
                    conditions,
                ],
            )
            .map_err(map_sqlite)?;
            Ok(SaveRule::Saved(tx.last_insert_rowid()))
        })
        .await
}

/// 設定の行が無ければ、オフのまま作る（ルールは設定より先に作れる）。
fn ensure_settings(tx: &Transaction<'_>, user_id: &str, bot_id: &str) -> Result<(), DbError> {
    tx.execute(
        "INSERT OR IGNORE INTO mail_settings (user_id, bot_id) VALUES (?1, ?2)",
        params![user_id, bot_id],
    )
    .map_err(map_sqlite)?;
    Ok(())
}

/// ルールを消す（消えたら `true`）。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn delete_rule(db: &Db, scope: &UserScope, id: i64) -> Result<bool, DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .execute(move |conn| {
            execute_changed(
                conn,
                "DELETE FROM mail_rules WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3",
                params![id, u, b],
            )
        })
        .await
}

// ─── メール ─────────────────────────────────────────────────────────────────

/// メール 1 行の列（[`mail_from_row`] の順）。`d` はまとめ、`g` は急ぎの通知。
const MAIL_SELECT: &str =
    "SELECT m.id, m.account_id, m.provider_message_id, m.status, m.rfc_message_id, m.sender_name, \
            m.sender_address, m.recipients, m.list_id, m.subject, m.received_at, m.attachments, \
            m.body_text, m.body_truncated, m.rule_id, m.skip_reason, m.rule_bypass, m.category, \
            m.urgent, m.summary, m.analysis, m.attempts, m.last_error, \
            (COALESCE(d.status, '') = 'sent' OR COALESCE(g.status, '') = 'sent'), a.email \
     FROM mail_messages m \
     LEFT JOIN user_google_accounts a ON a.id = m.account_id \
     LEFT JOIN mail_deliveries d ON d.id = m.digest_delivery_id \
     LEFT JOIN mail_deliveries g ON g.id = m.urgent_delivery_id";

fn mail_from_row(row: &Row<'_>) -> rusqlite::Result<StoredMail> {
    Ok(StoredMail {
        id: row.get(0)?,
        account_id: row.get(1)?,
        provider_message_id: row.get(2)?,
        status: row.get(3)?,
        rfc_message_id: row.get(4)?,
        sender_name: row.get(5)?,
        sender_address: row.get(6)?,
        recipients: serde_json::from_str(&row.get::<_, String>(7)?).unwrap_or_default(),
        list_id: row.get(8)?,
        subject: row.get(9)?,
        received_at: row.get(10)?,
        attachments: serde_json::from_str(&row.get::<_, String>(11)?).unwrap_or_default(),
        body_text: row.get(12)?,
        body_truncated: row.get::<_, i64>(13)? != 0,
        rule_id: row.get(14)?,
        skip_reason: row.get(15)?,
        rule_bypass: row.get::<_, i64>(16)? != 0,
        category: row.get(17)?,
        urgent: row.get::<_, i64>(18)? != 0,
        summary: row.get(19)?,
        analysis: row.get(20)?,
        attempts: row.get(21)?,
        last_error: row.get(22)?,
        reported: row.get::<_, i64>(23)? != 0,
        account_email: row.get(24)?,
    })
}

/// `status` のメールのうち、いま処理してよいものを古い順に返す。何度か失敗したものは後ろに回す
/// （1 通の失敗が、後から届いたメールを止めないように）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn due_mails(
    db: &Db,
    scope: &UserScope,
    status: &'static str,
    now: String,
    limit: i64,
) -> Result<Vec<StoredMail>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_all(
                conn,
                &format!(
                    "{MAIL_SELECT} WHERE m.user_id = ?1 AND m.bot_id = ?2 AND m.status = ?3 \
                       AND (m.next_attempt_at IS NULL OR m.next_attempt_at <= ?4) \
                     ORDER BY m.attempts, m.id LIMIT ?5"
                ),
                params![u, b, status, now, limit],
                mail_from_row,
            )
        })
        .await
}

/// 取得した内容を保存する（`new` → `pending`）。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn save_content(
    db: &Db,
    scope: &UserScope,
    id: i64,
    label_ids: Vec<String>,
    mail: ParsedMail,
) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    let json = |e: serde_json::Error| DbError::Operation(format!("mail content: {e}"));
    let labels = serde_json::to_string(&label_ids).map_err(json)?;
    let recipients = serde_json::to_string(&mail.recipients).map_err(json)?;
    let attachments = serde_json::to_string(&mail.attachments).map_err(json)?;
    db.writer
        .execute(move |conn| {
            conn.execute(
                "UPDATE mail_messages SET status = 'pending', label_ids = ?4, recipients = ?5, \
                   attachments = ?6, rfc_message_id = ?7, sender_name = ?8, sender_address = ?9, \
                   list_id = ?10, subject = ?11, received_at = ?12, body_text = ?13, \
                   body_truncated = ?14, attempts = 0, next_attempt_at = NULL, last_error = NULL, \
                   updated_at = datetime('now', 'localtime') \
                 WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3 AND status = 'new'",
                params![
                    id,
                    u,
                    b,
                    labels,
                    recipients,
                    attachments,
                    mail.rfc_message_id,
                    mail.sender_name,
                    mail.sender_address,
                    mail.list_id,
                    mail.subject,
                    mail.received_at,
                    mail.body_text,
                    i64::from(mail.body_truncated),
                ],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 新着として扱わないメールにする（`new` → `ignored`）。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn mark_ignored(db: &Db, scope: &UserScope, id: i64) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .execute(move |conn| {
            conn.execute(
                "UPDATE mail_messages SET status = 'ignored', next_attempt_at = NULL, \
                   last_error = NULL, updated_at = datetime('now', 'localtime') \
                 WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3 AND status = 'new'",
                params![id, u, b],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// ルールで除外する（`pending` → `skipped`）。内容は残し、どのルールのどの版で除外したかを付ける。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn mark_skipped(
    db: &Db,
    scope: &UserScope,
    id: i64,
    rule_id: i64,
    rule_version: i64,
    reason: String,
) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .execute(move |conn| {
            conn.execute(
                "UPDATE mail_messages SET status = 'skipped', rule_id = ?4, rule_version = ?5, \
                   skip_reason = ?6, next_attempt_at = NULL, last_error = NULL, \
                   updated_at = datetime('now', 'localtime') \
                 WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3 AND status = 'pending'",
                params![id, u, b, rule_id, rule_version, reason],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 取得か要約の失敗を保存する。`next_attempt_at` が `None` なら、もう試さず「要確認」にする。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn record_failure(
    db: &Db,
    scope: &UserScope,
    id: i64,
    error: String,
    next_attempt_at: Option<String>,
) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .execute(move |conn| {
            conn.execute(
                "UPDATE mail_messages SET attempts = attempts + 1, last_error = ?4, \
                   next_attempt_at = ?5, \
                   status = CASE WHEN ?5 IS NULL THEN 'review' ELSE status END, \
                   updated_at = datetime('now', 'localtime') \
                 WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3 AND status IN ('new', 'pending')",
                params![id, u, b, error, next_attempt_at],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 急ぎの通知を予定してよい条件。
#[derive(Debug, Clone)]
pub struct UrgentPolicy {
    /// これより前に受信したメールは、急ぎでもまとめに回す（取り直した古いメールで鳴らさない）。
    pub received_after: String,
    /// これより後に予定した急ぎの通知を数える起点。
    pub count_from: String,
    /// その間の上限（超えた分はまとめに回す）。
    pub max: i64,
}

/// 分類・要約を保存する（`pending` → `done`）。急ぎで、まだ知らせておらず、`policy` に合えば、
/// 同じトランザクションで急ぎの通知を予定する。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn save_analysis(
    db: &Db,
    scope: &UserScope,
    id: i64,
    analysis: Analysis,
    now: String,
    policy: Option<UrgentPolicy>,
) -> Result<(), DbError> {
    let (u, b) = scope_keys(scope);
    let json = serde_json::to_string(&analysis)
        .map_err(|e| DbError::Operation(format!("mail analysis: {e}")))?;
    db.writer
        .transaction(move |tx| {
            let changed = execute_changed(
                tx,
                "UPDATE mail_messages SET status = 'done', category = ?4, urgent = ?5, \
                   summary = ?6, analysis = ?7, analyzed_at = ?8, rule_id = NULL, \
                   rule_version = NULL, skip_reason = NULL, next_attempt_at = NULL, \
                   last_error = NULL, updated_at = datetime('now', 'localtime') \
                 WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3 AND status = 'pending'",
                params![
                    id,
                    u,
                    b,
                    analysis.category().key(),
                    i64::from(analysis.urgent),
                    analysis.summary,
                    json,
                    now,
                ],
            )?;
            let Some(policy) = policy.filter(|_| changed && analysis.urgent) else {
                return Ok(());
            };
            let recent: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM mail_deliveries WHERE user_id = ?1 AND bot_id = ?2 \
                       AND kind = 'urgent' AND created_at > ?3",
                    params![u, b, policy.count_from],
                    |r| r.get(0),
                )
                .map_err(map_sqlite)?;
            if recent >= policy.max {
                return Ok(());
            }
            let wanted: Option<i64> = query_opt(
                tx,
                "SELECT id FROM mail_messages WHERE id = ?1 AND received_at > ?2 \
                   AND urgent_delivery_id IS NULL AND digest_delivery_id IS NULL",
                params![id, policy.received_after],
                |r| r.get(0),
            )?;
            if wanted.is_none() {
                return Ok(());
            }
            let delivery = insert_delivery(tx, &u, &b, "urgent", &format!("urgent:{id}"), 0)?;
            tx.execute(
                "UPDATE mail_messages SET urgent_delivery_id = ?2 WHERE id = ?1",
                params![id, delivery],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 除外・要確認・処理済みのメールを、もう一度処理する。除外したものはルールを当てずに処理する。
/// 内容を取れていないメールは、取得からやり直す。報告済みのメールは、処理し直しても再び報告しない。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn reprocess(db: &Db, scope: &UserScope, id: i64) -> Result<bool, DbError> {
    let (u, b) = scope_keys(scope);
    db.writer
        .execute(move |conn| {
            execute_changed(
                conn,
                "UPDATE mail_messages SET \
                   status = CASE WHEN body_text IS NULL THEN 'new' ELSE 'pending' END, \
                   rule_bypass = 1, attempts = 0, next_attempt_at = NULL, last_error = NULL, \
                   updated_at = datetime('now', 'localtime') \
                 WHERE id = ?1 AND user_id = ?2 AND bot_id = ?3 \
                   AND status IN ('skipped', 'review', 'done')",
                params![id, u, b],
            )
        })
        .await
}

/// 画面の一覧。`status` を絞り、`before` より古いものを新しい順に返す。`ignored` は出さない。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn list_mails(
    db: &Db,
    scope: &UserScope,
    status: Option<String>,
    before: Option<i64>,
    limit: i64,
) -> Result<Vec<StoredMail>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_all(
                conn,
                &format!(
                    "{MAIL_SELECT} WHERE m.user_id = ?1 AND m.bot_id = ?2 AND m.status <> 'ignored' \
                       AND (?3 IS NULL OR m.status = ?3) AND (?4 IS NULL OR m.id < ?4) \
                     ORDER BY m.id DESC LIMIT ?5"
                ),
                params![u, b, status, before, limit],
                mail_from_row,
            )
        })
        .await
}

/// メールを 1 通返す（他人・ほかの Bot のものは `None`）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn get_mail(db: &Db, scope: &UserScope, id: i64) -> Result<Option<StoredMail>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_opt(
                conn,
                &format!("{MAIL_SELECT} WHERE m.id = ?1 AND m.user_id = ?2 AND m.bot_id = ?3"),
                params![id, u, b],
                mail_from_row,
            )
        })
        .await
}

/// 状態ごとの件数（`ignored` を除く）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn count_by_status(db: &Db, scope: &UserScope) -> Result<Vec<(String, i64)>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_all(
                conn,
                "SELECT status, COUNT(*) FROM mail_messages \
                 WHERE user_id = ?1 AND bot_id = ?2 AND status <> 'ignored' GROUP BY status",
                params![u, b],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
        })
        .await
}

// ─── 通知 ───────────────────────────────────────────────────────────────────

/// 送る通知 1 件。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    pub id: i64,
    pub kind: String,
    pub skipped_count: i64,
    /// これまでに試した回数。
    pub attempts: i64,
}

fn insert_delivery(
    tx: &Transaction<'_>,
    user_id: &str,
    bot_id: &str,
    kind: &str,
    dedupe_key: &str,
    skipped: i64,
) -> Result<i64, DbError> {
    tx.execute(
        "INSERT INTO mail_deliveries (user_id, bot_id, kind, dedupe_key, skipped_count) \
         VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(user_id, bot_id, dedupe_key) DO NOTHING",
        params![user_id, bot_id, kind, dedupe_key, skipped],
    )
    .map_err(map_sqlite)?;
    tx.query_row(
        "SELECT id FROM mail_deliveries WHERE user_id = ?1 AND bot_id = ?2 AND dedupe_key = ?3",
        params![user_id, bot_id, dedupe_key],
        |r| r.get(0),
    )
    .map_err(map_sqlite)
}

/// まとめを 1 件予定し、まだ報告していないメールを結び付ける。対象が無ければ通知は作らず、起点だけ進める。
/// 急ぎとして知らせたメールは含めない（知らせられなかったものは含める）。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn schedule_digest(db: &Db, scope: &UserScope, now: String) -> Result<bool, DbError> {
    const UNREPORTED: &str = "user_id = ?1 AND bot_id = ?2 AND status IN ('done', 'review') \
         AND digest_delivery_id IS NULL \
         AND (urgent_delivery_id IS NULL OR EXISTS ( \
               SELECT 1 FROM mail_deliveries g WHERE g.id = mail_messages.urgent_delivery_id \
                 AND g.status IN ('failed', 'unknown')))";
    let (u, b) = scope_keys(scope);
    db.writer
        .transaction(move |tx| {
            let count: i64 = tx
                .query_row(
                    &format!("SELECT COUNT(*) FROM mail_messages WHERE {UNREPORTED}"),
                    params![u, b],
                    |r| r.get(0),
                )
                .map_err(map_sqlite)?;
            if count > 0 {
                let skipped: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM mail_messages m \
                         JOIN mail_settings s ON s.user_id = m.user_id AND s.bot_id = m.bot_id \
                         WHERE m.user_id = ?1 AND m.bot_id = ?2 AND m.status = 'skipped' \
                           AND m.created_at > s.digest_from",
                        params![u, b],
                        |r| r.get(0),
                    )
                    .map_err(map_sqlite)?;
                let id = insert_delivery(tx, &u, &b, "digest", &format!("digest:{now}"), skipped)?;
                tx.execute(
                    &format!(
                        "UPDATE mail_messages SET digest_delivery_id = ?3, \
                           updated_at = datetime('now', 'localtime') WHERE {UNREPORTED}"
                    ),
                    params![u, b, id],
                )
                .map_err(map_sqlite)?;
            }
            tx.execute(
                "UPDATE mail_settings SET digest_from = ?3 WHERE user_id = ?1 AND bot_id = ?2",
                params![u, b, now],
            )
            .map_err(map_sqlite)?;
            Ok(count > 0)
        })
        .await
}

/// 送信中のまま残った通知を「結果不明」にする（**全利用者横断**）。周期は、前の周期の全員分が終わってから
/// 始まるので、始めに残っているのは、送信中にサーバーか処理が止まったものだけ。届いた可能性があるので
/// 送り直さない。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn mark_interrupted(db: &Db, _cross: CrossUserAccess) -> Result<usize, DbError> {
    db.writer
        .execute(move |conn| {
            conn.execute(
                "UPDATE mail_deliveries SET status = 'unknown' WHERE status = 'sending'",
                [],
            )
            .map_err(map_sqlite)
        })
        .await
}

/// 送ってよい通知を古い順に返す。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn due_deliveries(
    db: &Db,
    scope: &UserScope,
    now: String,
) -> Result<Vec<Delivery>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_all(
                conn,
                "SELECT id, kind, skipped_count, attempts FROM mail_deliveries \
                 WHERE user_id = ?1 AND bot_id = ?2 AND status = 'pending' \
                   AND (next_attempt_at IS NULL OR next_attempt_at <= ?3) \
                 ORDER BY id LIMIT 20",
                params![u, b, now],
                |r| {
                    Ok(Delivery {
                        id: r.get(0)?,
                        kind: r.get(1)?,
                        skipped_count: r.get(2)?,
                        attempts: r.get(3)?,
                    })
                },
            )
        })
        .await
}

/// 通知に載せるメールを受信した順に返す。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn delivery_mails(
    db: &Db,
    scope: &UserScope,
    delivery_id: i64,
) -> Result<Vec<StoredMail>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_all(
                conn,
                &format!(
                    "{MAIL_SELECT} WHERE m.user_id = ?1 AND m.bot_id = ?2 \
                       AND (m.digest_delivery_id = ?3 OR m.urgent_delivery_id = ?3) \
                     ORDER BY m.received_at, m.id"
                ),
                params![u, b, delivery_id],
                mail_from_row,
            )
        })
        .await
}

/// 送り始める（`pending` → `sending`）。ほかで送り始めていれば `false`。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn start_delivery(db: &Db, id: i64) -> Result<bool, DbError> {
    db.writer
        .execute(move |conn| {
            execute_changed(
                conn,
                "UPDATE mail_deliveries SET status = 'sending', attempts = attempts + 1 \
                 WHERE id = ?1 AND status = 'pending'",
                params![id],
            )
        })
        .await
}

/// 送信の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryResult {
    Sent(String),
    /// この時刻に送り直す。
    Retry(String),
    /// あきらめる。まとめに載せていたメールは、次のまとめに回す。
    Failed,
}

/// 送信の結果を保存する。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn finish_delivery(db: &Db, id: i64, result: DeliveryResult) -> Result<(), DbError> {
    db.writer
        .transaction(move |tx| {
            let (status, sent_at, next) = match result {
                DeliveryResult::Sent(at) => ("sent", Some(at), None),
                DeliveryResult::Retry(at) => ("pending", None, Some(at)),
                DeliveryResult::Failed => ("failed", None, None),
            };
            tx.execute(
                "UPDATE mail_deliveries SET status = ?2, sent_at = ?3, next_attempt_at = ?4 \
                 WHERE id = ?1 AND status = 'sending'",
                params![id, status, sent_at, next],
            )
            .map_err(map_sqlite)?;
            if status == "failed" {
                tx.execute(
                    "UPDATE mail_messages SET digest_delivery_id = NULL WHERE digest_delivery_id = ?1",
                    params![id],
                )
                .map_err(map_sqlite)?;
            }
            Ok(())
        })
        .await
}

/// 画面に出す、最近の通知の結果。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryView {
    pub kind: String,
    pub status: String,
    pub created_at: String,
    pub sent_at: Option<String>,
}

/// 最近の通知を新しい順に返す。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn recent_deliveries(db: &Db, scope: &UserScope) -> Result<Vec<DeliveryView>, DbError> {
    let (u, b) = scope_keys(scope);
    db.read
        .read(move |conn| {
            query_all(
                conn,
                "SELECT kind, status, created_at, sent_at FROM mail_deliveries \
                 WHERE user_id = ?1 AND bot_id = ?2 ORDER BY id DESC LIMIT 5",
                params![u, b],
                |r| {
                    Ok(DeliveryView {
                        kind: r.get(0)?,
                        status: r.get(1)?,
                        created_at: r.get(2)?,
                        sent_at: r.get(3)?,
                    })
                },
            )
        })
        .await
}

/// 本人の Gemini API キーが登録されているか（画面の案内用。キーそのものは読まない）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn has_gemini_key(db: &Db, scope: &UserScope) -> Result<bool, DbError> {
    let (u, _) = scope_keys(scope);
    db.read
        .read(move |conn| {
            yuuka_db::query_exists(
                conn,
                "SELECT 1 FROM users WHERE id = ?1 AND gemini_api_key_encrypted IS NOT NULL",
                params![u],
            )
        })
        .await
}
