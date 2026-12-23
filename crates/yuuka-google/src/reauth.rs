//! Google の連携が切れたこと（`invalid_grant`）の記録と、本人への 1 回だけの通知の予定（issue #365）。
//!
//! 状態は Bot ごとではなく Google アカウントごとに `google_account_reauth` へ持つ。リフレッシュトークンを使う
//! 経路（カレンダー・Gmail・Drive バックアップ）はすべて `TokenRefresher`（[`crate::http`]）から [`guarded`] を
//! 通るので、どこで切れても同じ行に記録され、通知は 1 回になる。通知を送るのは supervisor の定期処理。

use std::future::Future;

use jiff::{SignedDuration, ZonedDateTime};
use rusqlite::params;
use yuuka_core::datetime::local_to_db;
use yuuka_core::{BotId, CrossUserAccess, DbError};
use yuuka_db::{execute_changed, map_sqlite, query_all, query_exists, query_opt};
use yuuka_web::Db;

use crate::ports::GoogleError;

/// 切れていると分かってから、Google へ確かめ直すまでの時間。失効は連携し直すまで直らないので間を空ける。
const RECHECK_HOURS: i64 = 24;
/// 通知が届かなかったときの待ち時間の上限（分）。
const MAX_NOTICE_BACKOFF_MINS: i64 = 24 * 60;

/// アカウントの連携の状態。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    /// 切れた記録が無い。
    Ok,
    /// 切れている。`recheck` なら、もう一度 Google へ確かめてよい。
    Broken { recheck: bool },
}

/// まだ知らせていない、連携切れの通知。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReauthNotice {
    pub account_id: i64,
    /// アカウントの利用者本人。
    pub user_id: String,
    /// 通知の送り主にする Bot（本人の Bot のうち最後に会話したもの。無ければ案内役）。
    pub bot_id: String,
    pub email: Option<String>,
}

/// リフレッシュトークンの交換（`refresh`）を行い、結果に応じて連携切れの記録を付け外しする。
///
/// 切れていると分かっているあいだは `refresh` を実行せずに [`GoogleError::InvalidGrant`] を返す。
/// 通信エラーなどの一時的な失敗では記録を変えない。`token_enc` は交換に使う（暗号化済みの）トークン。
///
/// # Errors
/// `refresh` の失敗をそのまま返す。状態を読めないときは [`GoogleError::Upstream`]。
pub(crate) async fn guarded(
    db: &Db,
    account_id: i64,
    token_enc: &str,
    refresh: impl Future<Output = Result<String, GoogleError>> + Send,
) -> Result<String, GoogleError> {
    guarded_at(db, account_id, token_enc, &ZonedDateTime::now(), refresh).await
}

async fn guarded_at(
    db: &Db,
    account_id: i64,
    token_enc: &str,
    now: &ZonedDateTime,
    refresh: impl Future<Output = Result<String, GoogleError>> + Send,
) -> Result<String, GoogleError> {
    let link = link_state(db, account_id, now)
        .await
        .map_err(|e| GoogleError::Upstream(e.to_string()))?;
    if link == (Link::Broken { recheck: false }) {
        return Err(GoogleError::InvalidGrant);
    }
    let result = refresh.await;
    let recorded = match &result {
        Ok(_) if link != Link::Ok => clear(db, account_id).await,
        Err(GoogleError::InvalidGrant) => mark_broken(db, account_id, token_enc, now).await,
        _ => Ok(()),
    };
    if let Err(e) = recorded {
        // 記録できなくても、呼び出し側には交換の結果を返す（次に使うときに記録し直す）。
        tracing::warn!(account_id, error = %e, "Google 連携の状態を保存できませんでした");
    }
    result
}

async fn link_state(db: &Db, account_id: i64, now: &ZonedDateTime) -> Result<Link, DbError> {
    let recheck_before = shifted(now, -RECHECK_HOURS * 60);
    db.read
        .read(move |conn| {
            let checked_at: Option<String> = query_opt(
                conn,
                "SELECT checked_at FROM google_account_reauth WHERE account_id = ?1",
                params![account_id],
                |r| r.get(0),
            )?;
            Ok(match checked_at {
                None => Link::Ok,
                Some(at) => Link::Broken {
                    recheck: at <= recheck_before,
                },
            })
        })
        .await
}

/// 切れたことを記録する。確かめているあいだに連携し直されていたら（トークンが替わっていたら）何もしない。
async fn mark_broken(
    db: &Db,
    account_id: i64,
    token_enc: &str,
    now: &ZonedDateTime,
) -> Result<(), DbError> {
    let (token_enc, now) = (token_enc.to_owned(), local_to_db(now));
    let newly = db
        .writer
        .transaction(move |tx| {
            let current = query_exists(
                tx,
                "SELECT 1 FROM user_google_accounts WHERE id = ?1 AND refresh_token_encrypted = ?2",
                params![account_id, token_enc],
            )?;
            if !current {
                return Ok(false);
            }
            let newly = execute_changed(
                tx,
                "INSERT OR IGNORE INTO google_account_reauth (account_id, detected_at, checked_at) \
                 VALUES (?1, ?2, ?2)",
                params![account_id, now],
            )?;
            if !newly {
                tx.execute(
                    "UPDATE google_account_reauth SET checked_at = ?2 WHERE account_id = ?1",
                    params![account_id, now],
                )
                .map_err(map_sqlite)?;
            }
            Ok(newly)
        })
        .await?;
    if newly {
        tracing::warn!(
            account_id,
            "Google の連携が切れています。本人が連携し直すまで、カレンダー・Drive・Gmail は使えません"
        );
    }
    Ok(())
}

/// 切れた記録を消す（確かめ直したら使えた）。
async fn clear(db: &Db, account_id: i64) -> Result<(), DbError> {
    db.writer
        .execute(move |conn| {
            conn.execute(
                "DELETE FROM google_account_reauth WHERE account_id = ?1",
                params![account_id],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 今送ってよい通知（全利用者）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
pub async fn due_notices(
    db: &Db,
    _cross: CrossUserAccess,
    now: &ZonedDateTime,
) -> Result<Vec<ReauthNotice>, DbError> {
    let now = local_to_db(now);
    db.read
        .read(move |conn| {
            query_all(
                conn,
                "SELECT a.id, a.user_id, a.email, \
                   (SELECT b.id FROM bots b WHERE b.user_id = a.user_id AND b.id <> ?2 \
                     ORDER BY (SELECT MAX(m.id) FROM message_logs m \
                                WHERE m.user_id = b.user_id AND m.bot_id = b.id) DESC NULLS LAST, \
                              b.created_at, b.id \
                     LIMIT 1) \
                 FROM google_account_reauth r JOIN user_google_accounts a ON a.id = r.account_id \
                 WHERE r.notice_status = 'pending' \
                   AND (r.notice_next_at IS NULL OR r.notice_next_at <= ?1) \
                 ORDER BY a.id",
                params![now, BotId::SYSTEM_DEFAULT],
                |r| {
                    Ok(ReauthNotice {
                        account_id: r.get(0)?,
                        user_id: r.get(1)?,
                        email: r.get(2)?,
                        bot_id: r
                            .get::<_, Option<String>>(3)?
                            .unwrap_or_else(|| BotId::SYSTEM_DEFAULT.to_owned()),
                    })
                },
            )
        })
        .await
}

/// 通知を送り始める。もう送られている・連携し直されたなら `false`（送らない）。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn start_notice(db: &Db, account_id: i64) -> Result<bool, DbError> {
    db.writer
        .execute(move |conn| {
            execute_changed(
                conn,
                "UPDATE google_account_reauth SET notice_status = 'sending' \
                 WHERE account_id = ?1 AND notice_status = 'pending'",
                params![account_id],
            )
        })
        .await
}

/// 通知の結果を保存する。届かなかったら、間を空けて送り直す。
///
/// # Errors
/// 書き込み失敗時 [`DbError`]。
pub async fn finish_notice(
    db: &Db,
    account_id: i64,
    delivered: bool,
    now: &ZonedDateTime,
) -> Result<(), DbError> {
    let now = now.clone();
    db.writer
        .transaction(move |tx| {
            let attempts: Option<i64> = query_opt(
                tx,
                "SELECT notice_attempts FROM google_account_reauth \
                 WHERE account_id = ?1 AND notice_status = 'sending'",
                params![account_id],
                |r| r.get(0),
            )?;
            let Some(attempts) = attempts else {
                return Ok(());
            };
            let (status, next_at) = if delivered {
                ("sent", None)
            } else {
                ("pending", Some(shifted(&now, notice_backoff(attempts))))
            };
            tx.execute(
                "UPDATE google_account_reauth SET notice_status = ?2, notice_next_at = ?3, \
                   notice_attempts = notice_attempts + 1 WHERE account_id = ?1",
                params![account_id, status, next_at],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .await
}

/// 1 分から倍々に延ばした待ち時間（分）。
fn notice_backoff(attempts: i64) -> i64 {
    let doublings = u32::try_from(attempts.clamp(0, 11)).unwrap_or(0);
    2i64.saturating_pow(doublings).min(MAX_NOTICE_BACKOFF_MINS)
}

/// `now` から `mins` 分ずらした日時（DB 保存形式）。
fn shifted(now: &ZonedDateTime, mins: i64) -> String {
    match now.checked_add(SignedDuration::from_mins(mins)) {
        Ok(at) => local_to_db(&at),
        Err(_) => local_to_db(now),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use yuuka_test_support::TestDb;

    fn at(mins: i64) -> ZonedDateTime {
        "2026-12-24T09:00:00+09:00[Asia/Tokyo]"
            .parse::<ZonedDateTime>()
            .unwrap()
            .checked_add(SignedDuration::from_mins(mins))
            .unwrap()
    }

    fn seeded() -> TestDb {
        let db = TestDb::migrated();
        db.exec(
            "INSERT INTO users (id, username, salt) VALUES ('u1', 'u1', 'x');
             INSERT INTO bots (id, user_id, name, created_at) VALUES
               ('old', 'u1', 'A', '2026-01-01 00:00:00'), ('new', 'u1', 'B', '2026-02-01 00:00:00');
             INSERT INTO user_google_accounts
               (id, user_id, email, refresh_token_encrypted, refresh_token_iv, refresh_token_tag, is_primary)
               VALUES (1, 'u1', 'me@example.com', 'token-1', 'iv', 'tag', 1);",
        );
        db
    }

    /// 決まった結果を返す交換。実際に Google を呼んだ回数も数える。
    async fn refresh(
        db: &Db,
        mins: i64,
        calls: &AtomicUsize,
        result: Result<String, GoogleError>,
    ) -> Result<String, GoogleError> {
        guarded_at(db, 1, "token-1", &at(mins), async {
            calls.fetch_add(1, Ordering::SeqCst);
            result
        })
        .await
    }

    async fn due(db: &Db, mins: i64) -> Vec<ReauthNotice> {
        due_notices(db, CrossUserAccess::for_scheduled_task(), &at(mins))
            .await
            .unwrap()
    }

    async fn relink(db: &Db, token: &str) {
        let s = |v: &str| v.to_owned();
        crate::repo::add_or_update_account(
            db,
            "u1",
            Some(s("me@example.com")),
            s(token),
            s("iv"),
            s("tag"),
            None,
            None,
            None,
        )
        .await
        .unwrap();
    }

    async fn needs_reauth(db: &Db) -> bool {
        crate::repo::list_accounts_safe(db, "u1").await.unwrap()[0].needs_reauth
    }

    #[tokio::test]
    async fn a_revoked_token_is_recorded_once_and_not_retried_for_a_day() {
        let db = seeded();
        let calls = AtomicUsize::new(0);
        for mins in [0, 15, 30] {
            let got = refresh(&db, mins, &calls, Err(GoogleError::InvalidGrant)).await;
            assert!(matches!(got, Err(GoogleError::InvalidGrant)));
        }
        assert_eq!(
            calls.load(Ordering::SeqCst),
            1,
            "切れているあいだは呼ばない"
        );
        assert!(needs_reauth(&db).await);
        assert_eq!(due(&db, 30).await.len(), 1);

        // 1 日たったら確かめ直す。まだ切れていれば、また 1 日待つ。
        let day = RECHECK_HOURS * 60;
        let _ = refresh(&db, day, &calls, Err(GoogleError::InvalidGrant)).await;
        let _ = refresh(&db, day + 15, &calls, Err(GoogleError::InvalidGrant)).await;
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // 使えるようになっていたら、記録を消す。
        let got = refresh(&db, day * 2, &calls, Ok("access".to_owned())).await;
        assert_eq!(got.unwrap(), "access");
        assert!(!needs_reauth(&db).await);
        assert!(due(&db, day * 2).await.is_empty());
    }

    #[tokio::test]
    async fn temporary_failures_are_not_reported() {
        let db = seeded();
        let calls = AtomicUsize::new(0);
        for mins in [0, 15] {
            let failure = GoogleError::Upstream("status 503".to_owned());
            let _ = refresh(&db, mins, &calls, Err(failure)).await;
        }
        assert_eq!(calls.load(Ordering::SeqCst), 2, "次の周期でやり直す");
        assert!(!needs_reauth(&db).await);
        assert!(due(&db, 15).await.is_empty());
    }

    #[tokio::test]
    async fn relinking_resets_the_state_so_the_next_failure_is_reported_again() {
        let db = seeded();
        let calls = AtomicUsize::new(0);
        let _ = refresh(&db, 0, &calls, Err(GoogleError::InvalidGrant)).await;
        assert!(start_notice(&db, 1).await.unwrap());
        finish_notice(&db, 1, true, &at(1)).await.unwrap();
        assert!(due(&db, 5000).await.is_empty(), "届いたら送り直さない");

        relink(&db, "token-2").await;
        assert!(!needs_reauth(&db).await);

        // 連携し直す前のトークンの失敗が遅れて返ってきても、切れた扱いにしない。
        let _ = refresh(&db, 2, &calls, Err(GoogleError::InvalidGrant)).await;
        assert!(!needs_reauth(&db).await);

        // 新しいトークンが切れたら、また知らせる。
        let _ = guarded_at(&db, 1, "token-2", &at(3), async {
            Err(GoogleError::InvalidGrant)
        })
        .await;
        assert_eq!(due(&db, 3).await.len(), 1);
    }

    #[tokio::test]
    async fn notices_are_sent_at_most_once_and_retried_only_when_undelivered() {
        let db = seeded();
        let calls = AtomicUsize::new(0);
        let _ = refresh(&db, 0, &calls, Err(GoogleError::InvalidGrant)).await;
        assert!(start_notice(&db, 1).await.unwrap());
        assert!(!start_notice(&db, 1).await.unwrap(), "二重に送り始めない");
        assert!(
            due(&db, 5000).await.is_empty(),
            "送信中に止まった通知は送り直さない"
        );

        finish_notice(&db, 1, false, &at(0)).await.unwrap();
        assert!(due(&db, 0).await.is_empty());
        assert_eq!(due(&db, 1).await.len(), 1);
        assert_eq!(notice_backoff(0), 1);
        assert_eq!(notice_backoff(3), 8);
        assert_eq!(notice_backoff(100), MAX_NOTICE_BACKOFF_MINS);
    }

    #[tokio::test]
    async fn the_notice_comes_from_the_bot_the_user_talked_to_last() {
        let db = seeded();
        let calls = AtomicUsize::new(0);
        let _ = refresh(&db, 0, &calls, Err(GoogleError::InvalidGrant)).await;
        let notice = due(&db, 0).await.remove(0);
        assert_eq!(notice.user_id, "u1");
        assert_eq!(notice.email.as_deref(), Some("me@example.com"));
        assert_eq!(notice.bot_id, "old", "会話が無ければ最初に作った Bot");

        db.exec(
            "INSERT INTO message_logs (user_id, bot_id, role, content) VALUES ('u1', 'new', 'user', 'x')",
        );
        assert_eq!(due(&db, 0).await[0].bot_id, "new");

        db.exec("DELETE FROM bots WHERE user_id = 'u1'");
        assert_eq!(due(&db, 0).await[0].bot_id, BotId::SYSTEM_DEFAULT);
    }
}
