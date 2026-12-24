//! 定期処理の本体。1 周期で、利用者 × Bot ごとに次を順に行う。
//!
//! 1. 同期: 前回の位置から増えたメールの ID を保存し、すべて保存できてから位置を進める。
//! 2. 取得: 保存した ID の内容を Gmail から取る。
//! 3. 分類・要約: 除外ルールを当て、残ったものを 1 通ずつ LLM に渡す。
//! 4. まとめ: 予定の時刻を過ぎていれば、まだ報告していないメールを 1 つの通知にする。
//! 5. 通知: 予定した通知（まとめ・急ぎ・再連携のお願い）を送る。
//!
//! 段階の間の受け渡しは DB だけなので、LLM や通知先が止まっていても 1・2 は進み、途中でサーバーが
//! 止まっても次の周期で続きから始まる。1 人にかける時間には上限があり、残りも同じように次の周期へ回す。
//!
//! 利用者どうしは並行に進めてよい（supervisor がそうする）。同じ利用者の分は順に進めること。同じ Google
//! アカウントを使えるのは本人だけなので、それで同じアカウントの同期が同時に走ることは無い。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use jiff::tz::TimeZone;
use jiff::ZonedDateTime;
use serde_json::Value;
use yuuka_core::datetime::{db_to_local, local_to_db, local_to_db_after};
use yuuka_core::{cron_util, CrossUserAccess, DbError, EmbedPart, UserScope};
use yuuka_google::gmail::{GmailError, GmailPort};
use yuuka_web::Db;

use crate::analysis;
use crate::mime;
use crate::model::{MailSettings, MailTarget, StoredMail, SyncState, SyncStatus};
use crate::repo::{self, DeliveryResult, UrgentPolicy};
use crate::report;
use crate::rules::{self, Effect, MailFacts};

/// Gmail の新着を確かめる間隔（分）。
const SYNC_INTERVAL_MINS: i64 = 5;
/// 本人の操作を待っている間に確かめ直す間隔（分）。
const WAITING_INTERVAL_MINS: i64 = 60;
/// 続けて失敗したときの間隔の上限（分）。
const MAX_BACKOFF_MINS: i64 = 60;
/// この回数続けて失敗したら、画面に失敗中と出す。
const FAILURES_TO_SHOW: i64 = 3;
/// 1 回の同期で読む履歴のページ数（超えた分は次の周期に続きから読む）。
const MAX_HISTORY_PAGES: usize = 20;
/// 履歴が切れたときに取り直す一覧のページ数。
const MAX_LIST_PAGES: usize = 4;
/// 履歴が切れたときに取り直す範囲の上限（日）。
const RESYNC_MAX_DAYS: i64 = 7;
/// 取り直すときに、前回の同期より前へ余分に見る幅（分）。重複は ID で除く。
const RESYNC_MARGIN_MINS: i64 = 10;
/// 1 周期に内容を取るメールの数。
const FETCH_PER_TICK: i64 = 30;
/// 1 周期にルールを当てるメールの数と、LLM に渡す数。
const RULES_PER_TICK: i64 = 50;
const LLM_PER_TICK: usize = 10;
/// 取得・要約をやり直すまでの間隔（分）。使い切ったら「要確認」にする。
const RETRY_MINS: [i64; 5] = [5, 15, 60, 180, 360];
/// LLM が応答しなかったとき、その利用者の分を休む時間（分）。
const LLM_PAUSE_MINS: i64 = 10;
/// 急ぎの通知の 1 時間あたりの上限（超えた分はまとめに回す）。
const URGENT_PER_HOUR: i64 = 5;
/// これより前に受信したメールは、急ぎの通知にしない（時間）。
const URGENT_MAX_AGE_HOURS: i64 = 24;
/// 通知を試す回数。
const MAX_DELIVERY_ATTEMPTS: i64 = 10;

/// LLM の応答。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmReply {
    Text(String),
    /// 本人の API キーが登録されていない（登録されるまで待つ。失敗には数えない）。
    NoKey,
    /// 応答が無い（障害・上限など）。
    Failed,
}

/// 分類・要約に使う LLM。ツールを渡す口は無い。
#[async_trait]
pub trait MailLlm: Send + Sync {
    /// 本人のキーで 1 回生成する。`schema` は応答の形。
    async fn generate(&self, user_id: &str, system: &str, prompt: &str, schema: Value) -> LlmReply;
}

/// 報告の届け先。本人だけに見える所へ送ること。
#[async_trait]
pub trait MailNotifier: Send + Sync {
    /// 1 通送る。送れたら `true`。
    async fn send(&self, user_id: &str, bot_id: &str, embed: EmbedPart) -> bool;
}

/// 同期の途中の失敗。
enum StepError {
    Gmail(GmailError),
    Db(DbError),
}

impl From<GmailError> for StepError {
    fn from(e: GmailError) -> Self {
        Self::Gmail(e)
    }
}

impl From<DbError> for StepError {
    fn from(e: DbError) -> Self {
        Self::Db(e)
    }
}

/// 同期で進めた位置。
struct Synced {
    history_id: String,
    /// 続けられたが、利用者に伝えたいこと。
    note: Option<String>,
}

/// メールの定期処理。
pub struct MailPipeline {
    db: Db,
    gmail: Arc<dyn GmailPort>,
    llm: Arc<dyn MailLlm>,
    notifier: Arc<dyn MailNotifier>,
    /// LLM が応答しなかった利用者と、休む期限（DB 保存形式の時刻）。
    llm_paused: Mutex<HashMap<String, String>>,
}

impl MailPipeline {
    /// 依存を束ねる。
    #[must_use]
    pub fn new(
        db: Db,
        gmail: Arc<dyn GmailPort>,
        llm: Arc<dyn MailLlm>,
        notifier: Arc<dyn MailNotifier>,
    ) -> Self {
        Self {
            db,
            gmail,
            llm,
            notifier,
            llm_paused: Mutex::new(HashMap::new()),
        }
    }

    /// 周期を始める。前の周期の後始末をして、今回進める対象を返す。失敗はログに残して続ける。
    ///
    /// 返した対象すべての [`MailPipeline::run`] が終わるまで、次の周期を始めないこと。送信中のまま残った
    /// 通知を、前の周期に止まったものとみなすため（[`repo::mark_interrupted`]）。
    pub async fn begin(&self, now: &ZonedDateTime, cross: CrossUserAccess) -> Vec<MailTarget> {
        match repo::mark_interrupted(&self.db, cross).await {
            Ok(0) => {}
            Ok(count) => tracing::warn!(count, "送信中に止まったメールの通知を結果不明にしました"),
            Err(e) => tracing::error!(error = %e, "メールの通知の状態を確かめられません"),
        }
        if let Err(e) = repo::purge_expired(&self.db, cross, local_to_db(now)).await {
            tracing::error!(error = %e, "保存期間を過ぎたメールを消せません");
        }
        repo::list_targets(&self.db, cross)
            .await
            .unwrap_or_else(|e| {
                tracing::error!(error = %e, "メールを確認する対象を読めません");
                Vec::new()
            })
    }

    /// 対象 1 つ分（利用者 × Bot）を進める。失敗はログに残して続ける（ログにメールの内容は出さない）。
    ///
    /// `limit` は、受信から要約までと、通知のそれぞれにかける時間の上限。過ぎたら新しい通信を始めず、残りを
    /// 次の周期へ回す。通信の途中では打ち切らないので（要約だけは打ち切り、応答が無かったものとして扱う）、
    /// 送ったかどうか分からない通知は残らない。
    pub async fn run(&self, target: &MailTarget, now: &ZonedDateTime, limit: Duration) {
        let scope = target.scope();
        let deadline = Instant::now() + limit;
        let steps = [
            ("同期", self.sync(&scope, now, deadline).await),
            ("取得", self.fetch(&scope, now, deadline).await),
            (
                "要約",
                self.analyze(target, &scope, now, deadline, limit).await,
            ),
            ("まとめ", self.digest(&target.settings, &scope, now).await),
            // 要約で時間を使い切っても、できている分は届ける。
            (
                "通知",
                self.deliver(&scope, now, Instant::now() + limit).await,
            ),
        ];
        for (step, result) in steps {
            if let Err(e) = result {
                tracing::error!(
                    user_id = %target.user_id, bot_id = %target.bot_id, step, error = %e,
                    "メールの処理で DB の操作に失敗しました"
                );
            }
        }
    }

    // ─── 1. 同期 ────────────────────────────────────────────────────────────

    async fn sync(
        &self,
        scope: &UserScope,
        now: &ZonedDateTime,
        deadline: Instant,
    ) -> Result<(), DbError> {
        let account = yuuka_google::repo::resolve_account_for_bot(
            &self.db,
            scope.user_id().as_str(),
            scope.bot_id().as_str(),
        )
        .await?;
        let Some(account) = account else {
            return Ok(());
        };
        let state = match repo::get_sync_state(&self.db, scope).await? {
            Some(state) if state.account_id == account.id => state,
            _ => {
                repo::reset_sync_state(&self.db, scope, account.id).await?;
                match repo::get_sync_state(&self.db, scope).await? {
                    Some(state) => state,
                    None => return Ok(()),
                }
            }
        };
        let now_db = local_to_db(now);
        if state
            .next_sync_at
            .as_deref()
            .is_some_and(|at| at > now_db.as_str())
        {
            return Ok(());
        }
        if !yuuka_google::repo::gmail_granted(&self.db, account.id).await? {
            return self
                .sync_failed(scope, &state, &GmailError::NotGranted, now)
                .await;
        }
        match self.pull(scope, &state, now, deadline).await {
            Ok(synced) => {
                repo::finish_sync(
                    &self.db,
                    scope,
                    account.id,
                    synced.history_id,
                    now_db,
                    local_to_db_after(now, SYNC_INTERVAL_MINS),
                    synced.note,
                )
                .await
            }
            Err(StepError::Gmail(e)) => self.sync_failed(scope, &state, &e, now).await,
            Err(StepError::Db(e)) => Err(e),
        }
    }

    async fn sync_failed(
        &self,
        scope: &UserScope,
        state: &SyncState,
        error: &GmailError,
        now: &ZonedDateTime,
    ) -> Result<(), DbError> {
        let (status, wait) = match error {
            GmailError::NeedsReauth => (SyncStatus::NeedsReauth, WAITING_INTERVAL_MINS),
            GmailError::NotGranted => (SyncStatus::NotGranted, WAITING_INTERVAL_MINS),
            _ => {
                let status = if state.status.needs_user() {
                    // 本人の操作を待っている間の通信エラーで状態を戻すと、同じお願いをまた送ってしまう。
                    state.status
                } else if state.failures + 1 >= FAILURES_TO_SHOW {
                    SyncStatus::Error
                } else {
                    SyncStatus::Active
                };
                (status, backoff(SYNC_INTERVAL_MINS, state.failures))
            }
        };
        tracing::warn!(
            user_id = %scope.user_id(), bot_id = %scope.bot_id(), error = %error,
            "Gmail の新着を確認できませんでした"
        );
        repo::fail_sync(
            &self.db,
            scope,
            status,
            error.to_string(),
            local_to_db(now),
            local_to_db_after(now, wait),
        )
        .await
    }

    /// 前回の位置から増えたメールの ID を保存し、次の位置を返す。
    async fn pull(
        &self,
        scope: &UserScope,
        state: &SyncState,
        now: &ZonedDateTime,
        deadline: Instant,
    ) -> Result<Synced, StepError> {
        let account_id = state.account_id;
        let Some(start) = state.history_id.as_deref() else {
            // 初めての同期。現在の位置だけを覚え、過去のメールは取り込まない。
            return Ok(Synced {
                history_id: self.gmail.current_history_id(account_id).await?,
                note: None,
            });
        };
        let mut token: Option<String> = None;
        let mut last_record: Option<String> = None;
        for _ in 0..MAX_HISTORY_PAGES {
            let page = match self
                .gmail
                .history(account_id, start, token.as_deref())
                .await
            {
                Ok(page) => page,
                Err(GmailError::NotFound) => return self.pull_again(scope, state, now).await,
                Err(e) => return Err(e.into()),
            };
            repo::insert_refs(&self.db, scope, account_id, page.messages).await?;
            if page.next_page_token.is_none() {
                return Ok(Synced {
                    history_id: newer(start, page.history_id),
                    note: None,
                });
            }
            last_record = page.last_record_id.or(last_record);
            token = page.next_page_token;
            if Instant::now() >= deadline {
                break;
            }
        }
        // 残りは次の周期に、読み終えた所から続ける。
        Ok(Synced {
            history_id: newer(start, last_record),
            note: None,
        })
    }

    /// 履歴が古すぎて差分を取れないとき、期間を区切った一覧から取り直す。既にあるメールは増えない。
    async fn pull_again(
        &self,
        scope: &UserScope,
        state: &SyncState,
        now: &ZonedDateTime,
    ) -> Result<Synced, StepError> {
        let account_id = state.account_id;
        // 一覧を読んでいる間に届いたメールを落とさないよう、位置を先に取る。
        let history_id = self.gmail.current_history_id(account_id).await?;
        let now_secs = now.timestamp().as_second();
        let oldest = now_secs - RESYNC_MAX_DAYS * 24 * 60 * 60;
        let since = state
            .last_synced_at
            .as_deref()
            .and_then(db_to_local)
            .map_or(oldest, |at| {
                at.timestamp().as_second() - RESYNC_MARGIN_MINS * 60
            });
        let mut token: Option<String> = None;
        for _ in 0..MAX_LIST_PAGES {
            let page = self
                .gmail
                .list_since(account_id, since.max(oldest), token.as_deref())
                .await?;
            repo::insert_refs(&self.db, scope, account_id, page.messages).await?;
            token = page.next_page_token;
            if token.is_none() {
                break;
            }
        }
        let note = if token.is_some() {
            Some("止まっていた間のメールが多く、古い一部を取り込めませんでした。".to_owned())
        } else if since < oldest {
            Some(format!(
                "止まっていた期間が長いため、直近{RESYNC_MAX_DAYS}日より前のメールは取り込んでいません。"
            ))
        } else {
            None
        };
        Ok(Synced { history_id, note })
    }

    // ─── 2. 取得 ────────────────────────────────────────────────────────────

    async fn fetch(
        &self,
        scope: &UserScope,
        now: &ZonedDateTime,
        deadline: Instant,
    ) -> Result<(), DbError> {
        // Gmail に届かない間は試さない（障害の間に、メールの再試行の回数を使い切らないように）。
        let healthy = repo::get_sync_state(&self.db, scope)
            .await?
            .is_some_and(|s| s.status == SyncStatus::Active && s.failures == 0);
        if !healthy {
            return Ok(());
        }
        let mails =
            repo::due_mails(&self.db, scope, "new", local_to_db(now), FETCH_PER_TICK).await?;
        for mail in mails {
            if Instant::now() >= deadline {
                break;
            }
            match self
                .gmail
                .message(mail.account_id, &mail.provider_message_id)
                .await
            {
                Ok(message) if mime::is_incoming(&message.label_ids) => {
                    let parsed = mime::parse(&message, &TimeZone::system());
                    repo::save_content(&self.db, scope, mail.id, message.label_ids, parsed).await?;
                }
                // 送信済み・下書き・迷惑メール、または取得の前に消えたメール。
                Ok(_) | Err(GmailError::NotFound) => {
                    repo::mark_ignored(&self.db, scope, mail.id).await?;
                }
                Err(GmailError::Upstream(what)) => {
                    self.mail_failed(scope, &mail, what, now).await?;
                    break;
                }
                // 連携・許可・回数の上限の問題は、メールのせいではないので数えない。
                Err(_) => break,
            }
        }
        Ok(())
    }

    /// 取得・要約の失敗を保存する。
    async fn mail_failed(
        &self,
        scope: &UserScope,
        mail: &StoredMail,
        error: String,
        now: &ZonedDateTime,
    ) -> Result<(), DbError> {
        let next = usize::try_from(mail.attempts)
            .ok()
            .and_then(|done| RETRY_MINS.get(done))
            .map(|mins| local_to_db_after(now, *mins));
        repo::record_failure(&self.db, scope, mail.id, error, next).await
    }

    // ─── 3. 分類・要約 ──────────────────────────────────────────────────────

    async fn analyze(
        &self,
        target: &MailTarget,
        scope: &UserScope,
        now: &ZonedDateTime,
        deadline: Instant,
        llm_limit: Duration,
    ) -> Result<(), DbError> {
        let now_db = local_to_db(now);
        let mails =
            repo::due_mails(&self.db, scope, "pending", now_db.clone(), RULES_PER_TICK).await?;
        if mails.is_empty() {
            return Ok(());
        }
        let rules = repo::list_rules(&self.db, scope).await?;
        let mut calls = 0usize;
        let mut llm_ready = !self.is_llm_paused(&target.user_id, &now_db);
        for mail in mails {
            if !mail.rule_bypass {
                let hit = rules::first_match(&rules, &facts(&mail));
                if let Some(rule) = hit.filter(|r| r.spec.effect == Effect::SkipAi) {
                    let reason = format!("ルール「{}」に一致", rule.spec.name);
                    repo::mark_skipped(&self.db, scope, mail.id, rule.id, rule.version, reason)
                        .await?;
                    continue;
                }
            }
            // LLM を使えなくても、残りのメールの除外は続ける。
            if !llm_ready || calls >= LLM_PER_TICK || Instant::now() >= deadline {
                continue;
            }
            calls += 1;
            let prompt = analysis::prompt(&mail);
            let reply = self.llm.generate(
                &target.user_id,
                analysis::SYSTEM_INSTRUCTION,
                &prompt,
                analysis::response_schema(),
            );
            let reply = tokio::time::timeout(llm_limit, reply)
                .await
                .unwrap_or(LlmReply::Failed);
            match reply {
                LlmReply::Text(text) => match analysis::parse_response(&text, &mail) {
                    Ok(result) => {
                        let policy = target.settings.urgent_enabled.then(|| UrgentPolicy {
                            received_after: local_to_db_after(now, -URGENT_MAX_AGE_HOURS * 60),
                            count_from: local_to_db_after(now, -60),
                            max: URGENT_PER_HOUR,
                        });
                        repo::save_analysis(
                            &self.db,
                            scope,
                            mail.id,
                            result,
                            now_db.clone(),
                            policy,
                        )
                        .await?;
                    }
                    Err(reason) => self.mail_failed(scope, &mail, reason, now).await?,
                },
                LlmReply::NoKey => llm_ready = false,
                LlmReply::Failed => {
                    llm_ready = false;
                    self.pause_llm(&target.user_id, local_to_db_after(now, LLM_PAUSE_MINS));
                    self.mail_failed(scope, &mail, "Gemini が応答しませんでした".to_owned(), now)
                        .await?;
                }
            }
        }
        Ok(())
    }

    fn is_llm_paused(&self, user_id: &str, now: &str) -> bool {
        let guard = self.llm_paused.lock().unwrap_or_else(|e| e.into_inner());
        guard.get(user_id).is_some_and(|until| until.as_str() > now)
    }

    fn pause_llm(&self, user_id: &str, until: String) {
        let mut guard = self.llm_paused.lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(user_id.to_owned(), until);
    }

    // ─── 4. まとめ ──────────────────────────────────────────────────────────

    async fn digest(
        &self,
        settings: &MailSettings,
        scope: &UserScope,
        now: &ZonedDateTime,
    ) -> Result<(), DbError> {
        if digest_is_due(settings, now) {
            repo::schedule_digest(&self.db, scope, local_to_db(now)).await?;
        }
        Ok(())
    }

    // ─── 5. 通知 ────────────────────────────────────────────────────────────

    async fn deliver(
        &self,
        scope: &UserScope,
        now: &ZonedDateTime,
        deadline: Instant,
    ) -> Result<(), DbError> {
        for delivery in repo::due_deliveries(&self.db, scope, local_to_db(now)).await? {
            // 送り始める前にだけ確かめる（送信中のまま残さない）。
            if Instant::now() >= deadline {
                break;
            }
            let mails = repo::delivery_mails(&self.db, scope, delivery.id).await?;
            let embed = match delivery.kind.as_str() {
                "reauth" => Some(report::reauth_embed()),
                "urgent" => mails.first().map(report::urgent_embed),
                _ if mails.is_empty() => None,
                _ => Some(report::digest_embed(&mails, delivery.skipped_count)),
            };
            if !repo::start_delivery(&self.db, delivery.id).await? {
                continue;
            }
            let sent = match embed {
                Some(embed) => {
                    self.notifier
                        .send(scope.user_id().as_str(), scope.bot_id().as_str(), embed)
                        .await
                }
                None => {
                    // 送る前にメールが消された（保存期間・本人の削除）。
                    repo::finish_delivery(&self.db, delivery.id, DeliveryResult::Failed).await?;
                    continue;
                }
            };
            let result = if sent {
                DeliveryResult::Sent(local_to_db(now))
            } else if delivery.attempts + 1 >= MAX_DELIVERY_ATTEMPTS {
                DeliveryResult::Failed
            } else {
                DeliveryResult::Retry(local_to_db_after(now, backoff(1, delivery.attempts)))
            };
            repo::finish_delivery(&self.db, delivery.id, result).await?;
        }
        Ok(())
    }
}

/// ルールと比べる項目。
#[must_use]
pub fn facts(mail: &StoredMail) -> MailFacts<'_> {
    MailFacts {
        from: mail.sender_address.as_deref(),
        to: &mail.recipients,
        subject: mail.subject.as_deref(),
        list_id: mail.list_id.as_deref(),
    }
}

/// 前回のまとめより後に、予定の時刻が来ているか。サーバーが止まっていて過ぎた分は、1 回にまとめる。
fn digest_is_due(settings: &MailSettings, now: &ZonedDateTime) -> bool {
    match db_to_local(&settings.digest_from) {
        Some(from) => cron_util::latest_due(&settings.digest_cron, &from, now, None).is_some(),
        None => true,
    }
}

/// 大きい方の historyId（位置を戻さない）。
fn newer(current: &str, candidate: Option<String>) -> String {
    let number = |s: &str| s.parse::<u64>().ok();
    match candidate {
        Some(next) if number(&next) >= number(current) => next,
        _ => current.to_owned(),
    }
}

/// `base` 分から倍々に延ばした待ち時間（分）。
fn backoff(base: i64, failures: i64) -> i64 {
    let doublings = u32::try_from(failures.clamp(0, 10)).unwrap_or(0);
    base.saturating_mul(2i64.saturating_pow(doublings))
        .min(MAX_BACKOFF_MINS)
}
