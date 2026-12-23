//! メール機能の Web-API（すべてログインした本人・Bot スコープ）。
//!
//! - `GET  /api/mail/settings`            設定・連携と同期の状態・件数
//! - `POST /api/mail/settings`            設定の変更（変えるキーだけ）
//! - `GET  /api/mail/rules`               除外ルールの一覧（当てる順）
//! - `POST /api/mail/rules/save`          ルールの登録・更新（`id` があれば更新）
//! - `POST /api/mail/rules/delete`        ルールの削除（`id`）
//! - `POST /api/mail/rules/preview`       保存済みのメールに当てたときの結果（何も変えない）
//! - `GET  /api/mail/messages`            メールの一覧（`status`・`before` で絞る。本文は含めない）
//! - `GET  /api/mail/messages/{id}`       メール 1 通（本文と要約の詳細）
//! - `POST /api/mail/messages/reprocess`  除外の解除・要確認のやり直し（`id`）
//! - `POST /api/mail/messages/delete-all` 保存したメールをすべて消す
//!
//! 設定・ルールを変えられるのはこの入口だけ。受信メールの処理（[`crate::pipeline`]）からは呼ばない。
//! 本文は文字だけを JSON で返し、HTML は返さない。

use axum::extract::{Path, Query, State};
use axum::response::Response;
use axum::routing::{get, post};
use axum::Router;
use jiff::{SignedDuration, ZonedDateTime};
use serde::Deserialize;
use serde_json::{json, Value};
use yuuka_core::cron_util;
use yuuka_core::datetime::{db_to_local, local_to_db};
use yuuka_core::{DbError, UserScope};
use yuuka_web::error::{bad_request, not_found};
use yuuka_web::response::{json_ok, ok_message};
use yuuka_web::{resolve_scope, ApiError, AppState, AuthenticatedUser, Db, ScopedJson};

use crate::model::{
    MailSettings, StoredMail, DEFAULT_DIGEST_CRON, DEFAULT_RETENTION_DAYS, MAX_RETENTION_DAYS,
    MIN_RETENTION_DAYS,
};
use crate::pipeline::facts;
use crate::repo::{self, SaveRule};
use crate::report::gmail_link;
use crate::rules::{RuleSpec, MAX_RULES};

/// 一覧の 1 ページの件数。
const PAGE_SIZE: i64 = 50;
/// ルールの下見で当てるメールの件数。
const PREVIEW_MAILS: i64 = 300;
/// ルールの下見で件名を返す件数。
const PREVIEW_SAMPLES: usize = 10;
/// まとめの間隔の下限（時間）。
const MIN_DIGEST_INTERVAL_HOURS: i64 = 1;
/// 絞り込みに使える状態。
const LIST_STATUSES: [&str; 5] = ["new", "pending", "done", "skipped", "review"];

/// メール機能のルータ（`AppState` 上でマージされる）。
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/mail/settings", get(settings_get).post(settings_save))
        .route("/api/mail/rules", get(rules_list))
        .route("/api/mail/rules/save", post(rules_save))
        .route("/api/mail/rules/delete", post(rules_delete))
        .route("/api/mail/rules/preview", post(rules_preview))
        .route("/api/mail/messages", get(messages_list))
        .route("/api/mail/messages/{id}", get(messages_get))
        .route("/api/mail/messages/reprocess", post(messages_reprocess))
        .route("/api/mail/messages/delete-all", post(messages_delete_all))
}

#[derive(Debug, Deserialize)]
struct BotQuery {
    #[serde(default, rename = "botId")]
    bot_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IdInput {
    id: i64,
}

// ─── 設定 ───────────────────────────────────────────────────────────────────

/// 使う Google アカウント。
struct Account {
    email: Option<String>,
    gmail_granted: bool,
}

async fn account_for(db: &Db, scope: &UserScope) -> Result<Option<Account>, DbError> {
    let resolved = yuuka_google::repo::resolve_account_for_bot(
        db,
        scope.user_id().as_str(),
        scope.bot_id().as_str(),
    )
    .await?;
    let Some(account) = resolved else {
        return Ok(None);
    };
    Ok(Some(Account {
        email: yuuka_google::repo::get_account(db, account.id)
            .await?
            .and_then(|a| a.email),
        gmail_granted: yuuka_google::repo::gmail_granted(db, account.id).await?,
    }))
}

/// まだ保存していないときの設定（オフ）。
fn default_settings() -> MailSettings {
    MailSettings {
        enabled: false,
        consented_at: None,
        digest_cron: DEFAULT_DIGEST_CRON.to_owned(),
        urgent_enabled: true,
        retention_days: DEFAULT_RETENTION_DAYS,
        digest_from: local_to_db(&ZonedDateTime::now()),
    }
}

async fn settings_view(db: &Db, scope: &UserScope) -> Result<Value, DbError> {
    let settings = repo::get_settings(db, scope)
        .await?
        .unwrap_or_else(default_settings);
    let account = account_for(db, scope).await?;
    let sync = repo::get_sync_state(db, scope).await?;
    let counts: serde_json::Map<String, Value> = repo::count_by_status(db, scope)
        .await?
        .into_iter()
        .map(|(status, count)| (status, Value::from(count)))
        .collect();
    let next_digest = db_to_local(&settings.digest_from)
        .filter(|_| settings.enabled)
        .and_then(|from| cron_util::next_after(&settings.digest_cron, &from))
        .map(|at| local_to_db(&at));
    let gemini_ready = repo::has_gemini_key(db, scope).await?;
    let deliveries = repo::recent_deliveries(db, scope).await?;
    Ok(json!({
        "settings": {
            "enabled": settings.enabled,
            "digestCron": settings.digest_cron,
            "urgentEnabled": settings.urgent_enabled,
            "retentionDays": settings.retention_days,
        },
        "account": account.map(|a| json!({
            "email": a.email,
            "gmailGranted": a.gmail_granted,
        })),
        "sync": sync.map(|s| json!({
            "status": s.status.key(),
            "lastSyncedAt": s.last_synced_at,
            "lastError": s.last_error,
        })),
        "geminiReady": gemini_ready,
        "nextDigestAt": next_digest,
        "counts": counts,
        "deliveries": deliveries,
    }))
}

async fn settings_get(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(q): Query<BotQuery>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, q.bot_id.as_deref()).await?;
    let mut view = settings_view(&db, &scope).await?;
    if let Some(view) = view.as_object_mut() {
        view.insert("success".to_owned(), Value::Bool(true));
    }
    Ok(json_ok(view))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsInput {
    enabled: Option<bool>,
    /// 有効にするとき、本文の送り先・保存の説明に同意したこと。
    #[serde(default)]
    consent: bool,
    digest_cron: Option<String>,
    urgent_enabled: Option<bool>,
    retention_days: Option<i64>,
}

async fn settings_save(
    user: AuthenticatedUser,
    State(db): State<Db>,
    ScopedJson { bot_id, value }: ScopedJson<SettingsInput>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, bot_id.as_deref()).await?;
    let now = local_to_db(&ZonedDateTime::now());
    let before = repo::get_settings(&db, &scope)
        .await?
        .unwrap_or_else(default_settings);
    let mut next = before.clone();

    if let Some(cron) = value.digest_cron {
        let cron = cron.trim().to_owned();
        if !cron_util::is_valid(&cron) {
            return Ok(bad_request("まとめの時刻の指定が正しくありません。"));
        }
        // 1 回しか発火しない式は間隔が無い（`None`）ので、そのまま通す。
        let too_often = cron_util::min_interval(&cron)
            .is_some_and(|gap| gap < SignedDuration::from_hours(MIN_DIGEST_INTERVAL_HOURS));
        if too_often {
            return Ok(bad_request("まとめの間隔は1時間以上にしてください。"));
        }
        if cron != before.digest_cron {
            next.digest_cron = cron;
            // 変える前の起点から数えると、変えた直後に過ぎた時刻の分が届いてしまう。
            next.digest_from = now.clone();
        }
    }
    if let Some(days) = value.retention_days {
        if !(MIN_RETENTION_DAYS..=MAX_RETENTION_DAYS).contains(&days) {
            return Ok(bad_request(&format!(
                "保存する日数は{MIN_RETENTION_DAYS}〜{MAX_RETENTION_DAYS}日で指定してください。"
            )));
        }
        next.retention_days = days;
    }
    if let Some(urgent) = value.urgent_enabled {
        next.urgent_enabled = urgent;
    }
    match value.enabled {
        Some(true) if !before.enabled => {
            if !value.consent {
                return Ok(bad_request(
                    "メール本文の送り先と保存についての説明を確認し、同意してください。",
                ));
            }
            match account_for(&db, &scope).await? {
                Some(account) if account.gmail_granted => {}
                _ => {
                    return Ok(bad_request(
                        "先に Google アカウントで Gmail の読み取りを許可してください。",
                    ))
                }
            }
            next.enabled = true;
            next.consented_at = Some(now.clone());
            next.digest_from = now;
        }
        Some(false) => {
            // 入れ直すときは、もう一度説明を見てもらう。
            next.enabled = false;
            next.consented_at = None;
        }
        _ => {}
    }
    let stopped = before.enabled && !next.enabled;
    repo::save_settings(&db, &scope, next).await?;
    if stopped {
        repo::clear_sync_state(&db, &scope).await?;
    }
    Ok(ok_message("メールの設定を保存しました。"))
}

// ─── ルール ─────────────────────────────────────────────────────────────────

async fn rules_list(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(q): Query<BotQuery>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, q.bot_id.as_deref()).await?;
    let rules = repo::list_rules(&db, &scope).await?;
    Ok(json_ok(json!({ "success": true, "rules": rules })))
}

#[derive(Debug, Deserialize)]
struct RuleInput {
    id: Option<i64>,
    rule: Value,
}

async fn rules_save(
    user: AuthenticatedUser,
    State(db): State<Db>,
    ScopedJson { bot_id, value }: ScopedJson<RuleInput>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, bot_id.as_deref()).await?;
    let spec = match RuleSpec::from_input(&value.rule) {
        Ok(spec) => spec,
        Err(message) => return Ok(bad_request(&message)),
    };
    Ok(match repo::save_rule(&db, &scope, value.id, spec).await? {
        SaveRule::Saved(id) => json_ok(json!({
            "success": true,
            "message": "ルールを保存しました。",
            "id": id,
        })),
        SaveRule::LimitReached => bad_request(&format!("ルールは{MAX_RULES}個までです。")),
        SaveRule::NotFound => not_found("ルールが見つかりません。"),
    })
}

async fn rules_delete(
    user: AuthenticatedUser,
    State(db): State<Db>,
    ScopedJson { bot_id, value }: ScopedJson<IdInput>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, bot_id.as_deref()).await?;
    Ok(if repo::delete_rule(&db, &scope, value.id).await? {
        ok_message("ルールを削除しました。")
    } else {
        not_found("ルールが見つかりません。")
    })
}

async fn rules_preview(
    user: AuthenticatedUser,
    State(db): State<Db>,
    ScopedJson { bot_id, value }: ScopedJson<RuleInput>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, bot_id.as_deref()).await?;
    let spec = match RuleSpec::from_input(&value.rule) {
        Ok(spec) => spec,
        Err(message) => return Ok(bad_request(&message)),
    };
    let mails = repo::list_mails(&db, &scope, None, None, PREVIEW_MAILS).await?;
    let hits: Vec<&StoredMail> = mails.iter().filter(|m| spec.matches(&facts(m))).collect();
    let samples: Vec<Value> = hits
        .iter()
        .take(PREVIEW_SAMPLES)
        .map(|m| {
            json!({
                "id": m.id,
                "subject": m.subject,
                "senderAddress": m.sender_address,
                "receivedAt": m.received_at,
            })
        })
        .collect();
    Ok(json_ok(json!({
        "success": true,
        "checked": mails.len(),
        "matched": hits.len(),
        "samples": samples,
    })))
}

// ─── メール ─────────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
struct ListQuery {
    #[serde(default, rename = "botId")]
    bot_id: Option<String>,
    #[serde(default)]
    status: Option<String>,
    /// この ID より古いものを返す（続きを読むとき）。
    #[serde(default)]
    before: Option<i64>,
}

/// 一覧に出す形（本文は含めない）。
fn mail_summary(mail: &StoredMail) -> Value {
    json!({
        "id": mail.id,
        "status": mail.status,
        "senderName": mail.sender_name,
        "senderAddress": mail.sender_address,
        "subject": mail.subject,
        "receivedAt": mail.received_at,
        "category": mail.category,
        "urgent": mail.urgent,
        "summary": mail.summary,
        "skipReason": mail.skip_reason,
        "lastError": mail.last_error,
        "reported": mail.reported,
        "attachmentCount": mail.attachments.len(),
        "gmailUrl": gmail_link(mail.account_email.as_deref(), mail.rfc_message_id.as_deref()),
    })
}

async fn messages_list(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Query(q): Query<ListQuery>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, q.bot_id.as_deref()).await?;
    let status = q.status.filter(|s| !s.is_empty());
    if status
        .as_deref()
        .is_some_and(|s| !LIST_STATUSES.contains(&s))
    {
        return Ok(bad_request("状態の指定が正しくありません。"));
    }
    // 続きがあるかを知るため、1 件多く読む。
    let mut mails = repo::list_mails(&db, &scope, status, q.before, PAGE_SIZE + 1).await?;
    let page = usize::try_from(PAGE_SIZE).unwrap_or(usize::MAX);
    let has_more = mails.len() > page;
    mails.truncate(page);
    Ok(json_ok(json!({
        "success": true,
        "messages": mails.iter().map(mail_summary).collect::<Vec<_>>(),
        "hasMore": has_more,
    })))
}

async fn messages_get(
    user: AuthenticatedUser,
    State(db): State<Db>,
    Path(id): Path<i64>,
    Query(q): Query<BotQuery>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, q.bot_id.as_deref()).await?;
    let Some(mail) = repo::get_mail(&db, &scope, id).await? else {
        return Ok(not_found("メールが見つかりません。"));
    };
    let analysis: Option<Value> = mail
        .analysis
        .as_deref()
        .and_then(|a| serde_json::from_str(a).ok());
    let mut view = mail_summary(&mail);
    if let Some(view) = view.as_object_mut() {
        view.insert("recipients".to_owned(), json!(mail.recipients));
        view.insert("attachments".to_owned(), json!(mail.attachments));
        view.insert("bodyText".to_owned(), json!(mail.body_text));
        view.insert("bodyTruncated".to_owned(), json!(mail.body_truncated));
        view.insert("analysis".to_owned(), json!(analysis));
    }
    Ok(json_ok(json!({ "success": true, "mail": view })))
}

async fn messages_reprocess(
    user: AuthenticatedUser,
    State(db): State<Db>,
    ScopedJson { bot_id, value }: ScopedJson<IdInput>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, bot_id.as_deref()).await?;
    let enabled = repo::get_settings(&db, &scope)
        .await?
        .is_some_and(|s| s.enabled);
    if !enabled {
        return Ok(bad_request(
            "メールの要約が無効です。先に有効にしてください。",
        ));
    }
    Ok(if repo::reprocess(&db, &scope, value.id).await? {
        ok_message("もう一度処理します。数分後に結果が出ます。")
    } else {
        not_found("処理し直せるメールが見つかりません。")
    })
}

async fn messages_delete_all(
    user: AuthenticatedUser,
    State(db): State<Db>,
    ScopedJson { bot_id, .. }: ScopedJson<Value>,
) -> Result<Response, ApiError> {
    let scope = resolve_scope(&user.0, &db, bot_id.as_deref()).await?;
    let deleted = repo::delete_all_mail(&db, &scope).await?;
    tracing::info!(
        user_id = %scope.user_id(), bot_id = %scope.bot_id(), deleted,
        "本人の操作で、保存していたメールを消しました"
    );
    Ok(ok_message(&format!(
        "保存していたメールを{deleted}件削除しました。Gmail のメールはそのままです。"
    )))
}
