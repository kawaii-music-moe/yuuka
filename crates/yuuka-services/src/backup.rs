//! ユーザー単位 Google Drive バックアップの定期実行サービス（§8・現行 `backupService.ts`）。
//!
//! Node は `node-cron("15 * * * *")` で毎時 15 分に発火し、`listAllUserIds()` で全ユーザーを走査する。
//! 各ユーザーの `getUserBackupConfig` を読み、無効はスキップ、`intervalHours`（既定 24・最短 1）を経過
//! （`Date.now() - lastRun >= intervalMs`）していればバックアップを実行する。Rust は、これを Bot ごとに判定する
//! （Node は利用者ごと）。1 つの Bot が失敗しても、送れた Bot を毎時間送り直さないため。
//!
//! ## スケジュールモデル（定期報告との違い）
//! 定期報告は per-report cron（`schedule_cron` を毎分判定）だが、**backup は固定間隔（`interval_hours`）+
//! 前回の実行時刻**で due 判定する。よってスケジュールは固定 [`Schedule::Cron`]`("15 * * * *")`（毎時 15 分に
//! 間隔判定）。前回の実行と、失敗したあと次に試す時刻は `bot_backup_state` にある。
//!
//! ## 実バックアップ（export/zip/upload/prune/結果の記録）は [`BackupRunner`] ポート越し
//! 実 Drive アップロードは `services → google` の逆依存を避けるため（[`crate::turn::PlaybookRunner`] と
//! 同思想）、services 所有のポート [`BackupRunner`] を supervisor（main.rs）で `GoogleBackupClient` へ
//! 橋渡しする。結果の記録はその先が担うため、このサービスは due 判定と走査だけを持つ。未配線
//! （`YUUKA_RUST_CRON` 無効/暗号鍵無し）時は [`NullBackupRunner`] へ縮退し、走査はするが実行は常に失敗
//! （Node の Google 未連携時と同じ非致命）。

use async_trait::async_trait;
use jiff::{SignedDuration, ZonedDateTime};
use yuuka_core::datetime::db_to_local;
use yuuka_core::{CrossUserAccess, DbError};
use yuuka_db::query_all;
use yuuka_web::Db;

use crate::context::ServiceContext;
use crate::schedule::{CronService, Schedule};

/// バックアップ間隔の下限（時間・Node `Math.max(1, intervalHours || 24)`）。
const MIN_INTERVAL_HOURS: i64 = 1;
/// 既定バックアップ間隔（時間・Node `intervalHours || 24`）。
const DEFAULT_INTERVAL_HOURS: i64 = 24;

/// 実バックアップ（export → zip → Drive アップロード → 世代管理 → 結果の記録）を起動するポート。
///
/// `services → google` の逆依存を避けるため services 所有（[`crate::turn::PlaybookRunner`] と同方式）。
/// 失敗は人間可読な文言を `Err`。
#[async_trait]
pub trait BackupRunner: Send + Sync {
    /// 利用者の Bot のうち `bot_ids` を Drive へバックアップする。`at` を、この回の時刻として記録する。
    ///
    /// # Errors
    /// 1 つでも送れなければ（設定不正・Google 未連携・上流失敗）、文言を `Err` で返す。
    async fn run_backup(
        &self,
        user_id: &str,
        bot_ids: &[String],
        at: &ZonedDateTime,
    ) -> Result<(), String>;
}

/// 未配線時の縮退ランナー（常に失敗＝走査はするが実行はされない・Node の Google 未連携と同じ非致命）。
pub struct NullBackupRunner;

#[async_trait]
impl BackupRunner for NullBackupRunner {
    async fn run_backup(
        &self,
        _user_id: &str,
        _bot_ids: &[String],
        _at: &ZonedDateTime,
    ) -> Result<(), String> {
        Err("Google Drive バックアップが未配線のため実行できません。".to_owned())
    }
}

/// 定期バックアップサービス。
pub struct BackupService;

#[async_trait]
impl CronService for BackupService {
    fn name(&self) -> &'static str {
        "backup"
    }

    fn schedule(&self) -> Schedule {
        // Node `cron.schedule("15 * * * *")`（毎時 15 分に間隔判定）。
        Schedule::Cron("15 * * * *".to_owned())
    }

    fn run_on_start(&self) -> bool {
        // Node は node-cron 登録のみで起動時 catch-up しない。かつ due 判定は last_run_at ベースで
        // あり、起動時即実行しても間隔内なら各ユーザーはスキップされる（冪等）が、Node パリティで false。
        false
    }

    async fn tick(&self, ctx: &ServiceContext) {
        if let Err(e) = process_due_backups(ctx, &ZonedDateTime::now()).await {
            tracing::error!(error = %e, "❌ バックアップ走査でエラー");
        }
    }
}

/// Bot 1 つのバックアップの設定（利用者ごと）と状態。
#[derive(Debug, Clone, PartialEq, Eq)]
struct BotBackupState {
    user_id: String,
    bot_id: String,
    enabled: bool,
    interval_hours: i64,
    last_run_at: Option<String>,
    /// 失敗したあと、次に試す時刻。
    retry_at: Option<String>,
}

/// 全ユーザーを走査し、間隔を経過した Bot のバックアップを利用者ごとに実行する（Node `backupTick`）。
async fn process_due_backups(ctx: &ServiceContext, now: &ZonedDateTime) -> Result<(), DbError> {
    let states = list_backup_states(&ctx.db, ctx.cross).await?;
    for (user_id, bot_ids) in due_by_user(states, now) {
        tracing::info!(user = %user_id, bots = bot_ids.len(), "⏰ [Backup] 定期バックアップを開始します");
        match ctx.backup.run_backup(&user_id, &bot_ids, now).await {
            Ok(()) => tracing::info!(user = %user_id, "✅ [Backup] 定期バックアップ完了"),
            // 1 ユーザーの失敗で走査全体を止めない（Node の per-user try/catch）。
            Err(e) => {
                tracing::error!(user = %user_id, error = %e, "❌ [Backup] 定期バックアップに失敗");
            }
        }
    }
    Ok(())
}

/// due の Bot を利用者ごとにまとめる（`states` は利用者ごとに並んでいる）。
fn due_by_user(states: Vec<BotBackupState>, now: &ZonedDateTime) -> Vec<(String, Vec<String>)> {
    let mut due: Vec<(String, Vec<String>)> = Vec::new();
    for state in states {
        if !is_due(&state, now) {
            continue;
        }
        match due.last_mut() {
            Some((user_id, bot_ids)) if *user_id == state.user_id => bot_ids.push(state.bot_id),
            _ => due.push((state.user_id, vec![state.bot_id])),
        }
    }
    due
}

/// バックアップが due か（有効 + 間隔経過・Node `backupTick` の判定）。
///
/// `intervalMs = max(1, intervalHours || 24) * 3600_000`。`lastRunAt` を DB 文字列（ローカル）として
/// 解釈し、`now - lastRun >= interval` なら due。`lastRunAt` 不在（未実行）は常に due（Node `lastRun=0`）。
/// 失敗したあとは、次に試す時刻まで due にしない。
fn is_due(state: &BotBackupState, now: &ZonedDateTime) -> bool {
    if !state.enabled {
        return false;
    }
    let retry_at = state.retry_at.as_deref().and_then(db_to_local);
    if retry_at.is_some_and(|at| at > *now) {
        return false;
    }
    // Node: `Math.max(1, conf.intervalHours || 24)`。0/NULL は 24 へ、その後 1 で下限クランプ。
    let hours = if state.interval_hours <= 0 {
        DEFAULT_INTERVAL_HOURS
    } else {
        state.interval_hours
    }
    .max(MIN_INTERVAL_HOURS);
    let interval = SignedDuration::from_hours(hours);

    let Some(last_run_raw) = state.last_run_at.as_deref().filter(|s| !s.is_empty()) else {
        return true; // 未実行（lastRun=0）は常に due。
    };
    // Node は `new Date(lastRunAt.replace(" ", "T"))`。空白/T 区切りの両方を許容する。
    let Some(last_run) = db_to_local(&last_run_raw.replace('T', " ")) else {
        // 解釈不能な last_run は「未実行」とみなし due（Node は NaN の減算＝due 側に倒れる）。
        return true;
    };
    now.duration_since(&last_run) >= interval
}

/// 全ユーザーのバックアップの設定と、Bot ごとの状態を横断で読む（利用者ごとに並べる）。
///
/// 状態の行が無い Bot（まだ 1 度も Bot ごとの記録をしていない）は、利用者の最終実行を前回とみなす。
///
/// 横断アクセスは cron/バッチ起点でしか作れない（[`CrossUserAccess`] 証憑必須・§7.3）。定期報告の
/// `list_enabled_*` と同規律で `UserScope` 経路から隔離する。無効ユーザーも含めて読み、due 判定は
/// [`is_due`] が担う（enabled=0 は false）。
///
/// # Errors
/// 読み取り失敗時 [`DbError`]。
async fn list_backup_states(
    db: &Db,
    _cross: CrossUserAccess,
) -> Result<Vec<BotBackupState>, DbError> {
    db.read
        .read(move |conn| {
            query_all(
                conn,
                "SELECT u.id, b.id, u.backup_enabled, u.backup_interval_hours, \
                        CASE WHEN s.bot_id IS NULL THEN u.backup_last_run_at \
                             ELSE s.last_run_at END, \
                        s.retry_at \
                   FROM users u JOIN bots b ON b.user_id = u.id \
                   LEFT JOIN bot_backup_state s ON s.bot_id = b.id \
                  WHERE u.backup_enabled = 1 \
                  ORDER BY u.created_at, u.id, b.created_at, b.id",
                [],
                |r| {
                    Ok(BotBackupState {
                        user_id: r.get(0)?,
                        bot_id: r.get(1)?,
                        enabled: r.get::<_, i64>(2)? != 0,
                        interval_hours: r.get(3)?,
                        last_run_at: r.get(4)?,
                        retry_at: r.get(5)?,
                    })
                },
            )
        })
        .await
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use yuuka_web::Db;

    use super::*;
    use crate::test_support::{ctx_with_backup, seeded_db};

    fn at(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> ZonedDateTime {
        jiff::civil::date(y, mo, d)
            .at(h, mi, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::system())
            .expect("valid local time")
    }

    fn state(enabled: bool, interval: i64, last_run: Option<&str>) -> BotBackupState {
        BotBackupState {
            user_id: "u".to_owned(),
            bot_id: "b".to_owned(),
            enabled,
            interval_hours: interval,
            last_run_at: last_run.map(str::to_owned),
            retry_at: None,
        }
    }

    #[test]
    fn a_failed_bot_waits_until_its_retry_time() {
        let failed = |retry_at: &str| BotBackupState {
            retry_at: Some(retry_at.to_owned()),
            ..state(true, 24, None)
        };
        let now = at(2026, 7, 8, 12, 15);
        assert!(!is_due(&failed("2026-07-08 13:15:00"), &now));
        assert!(is_due(&failed("2026-07-08 12:15:00"), &now));
    }

    #[test]
    fn disabled_is_never_due() {
        assert!(!is_due(&state(false, 24, None), &at(2026, 7, 8, 12, 0)));
    }

    #[test]
    fn never_run_is_due() {
        // last_run 不在（未実行）は常に due。
        assert!(is_due(&state(true, 24, None), &at(2026, 7, 8, 12, 0)));
        assert!(is_due(&state(true, 24, Some("")), &at(2026, 7, 8, 12, 0)));
    }

    #[test]
    fn due_when_interval_elapsed() {
        // 24h 間隔・前回 24h+ 前 → due。
        let now = at(2026, 7, 8, 12, 0);
        assert!(is_due(&state(true, 24, Some("2026-07-07 11:00:00")), &now));
    }

    #[test]
    fn not_due_within_interval() {
        // 24h 間隔・前回 1h 前 → まだ due でない。
        let now = at(2026, 7, 8, 12, 0);
        assert!(!is_due(&state(true, 24, Some("2026-07-08 11:00:00")), &now));
    }

    #[test]
    fn interval_zero_defaults_to_24h() {
        // interval=0 → 24h 既定（Node `intervalHours || 24`）。前回 12h 前はまだ due でない。
        let now = at(2026, 7, 8, 12, 0);
        assert!(!is_due(&state(true, 0, Some("2026-07-08 00:00:00")), &now));
        // 25h 前なら due。
        assert!(is_due(&state(true, 0, Some("2026-07-07 11:00:00")), &now));
    }

    #[test]
    fn min_interval_one_hour() {
        // interval=1（下限）・前回 1h ちょうど前 → due（>=）。
        let now = at(2026, 7, 8, 12, 0);
        assert!(is_due(&state(true, 1, Some("2026-07-08 11:00:00")), &now));
        // 30 分前 → まだ due でない。
        assert!(!is_due(&state(true, 1, Some("2026-07-08 11:30:00")), &now));
    }

    #[test]
    fn iso_t_separator_is_parsed() {
        // `T` 区切りの last_run（Node は replace(" ","T") で正規化）も解釈できる。
        let now = at(2026, 7, 8, 12, 0);
        assert!(is_due(&state(true, 1, Some("2026-07-08T10:00:00")), &now));
        assert!(!is_due(&state(true, 24, Some("2026-07-08T10:00:00")), &now));
    }

    #[test]
    fn garbage_last_run_is_treated_as_due() {
        assert!(is_due(
            &state(true, 24, Some("not-a-date")),
            &at(2026, 7, 8, 12, 0)
        ));
    }

    /// 実行された `user_id/bot_id` を記録する [`BackupRunner`]。
    struct RecordingRunner {
        ran: Mutex<Vec<String>>,
        ok: bool,
    }

    #[async_trait]
    impl BackupRunner for RecordingRunner {
        async fn run_backup(
            &self,
            user_id: &str,
            bot_ids: &[String],
            _at: &ZonedDateTime,
        ) -> Result<(), String> {
            self.ran
                .lock()
                .unwrap()
                .push(format!("{user_id}/{}", bot_ids.join(",")));
            if self.ok {
                Ok(())
            } else {
                Err("boom".to_owned())
            }
        }
    }

    /// 実 `users` スキーマ（migrations 適用）で DB を開き、指定行を writer 経由で仕込む。
    ///
    /// `users` は core テーブルで migrations（V17 baseline）が backup 列込みで作る。テスト用の
    /// 縮小 DDL を先置きすると `idx_users_username` 作成でスキーマ衝突するため、空ファイルから
    /// migrations に作らせてから INSERT する（NOT NULL の username/salt はダミー値）。どの利用者も Bot
    /// `<id>-1` と `<id>-2` を持つ。
    async fn seed(rows: &[(&str, i64, i64, Option<&str>)]) -> (Db, yuuka_test_support::TestDb) {
        let (db, test_db) = seeded_db(&[]);
        for (uid, enabled, interval, last_run) in rows {
            let (uid, last_run) = ((*uid).to_owned(), last_run.map(str::to_owned));
            let (enabled, interval) = (*enabled, *interval);
            db.writer
                .execute(move |conn| {
                    conn.execute(
                        "INSERT INTO users \
                         (id, username, salt, backup_enabled, \
                          backup_interval_hours, backup_last_run_at) \
                         VALUES (?1, ?1, 'x', ?2, ?3, ?4)",
                        rusqlite::params![uid, enabled, interval, last_run],
                    )
                    .map_err(yuuka_db::map_sqlite)?;
                    conn.execute(
                        "INSERT INTO bots (id, user_id, name, created_at) \
                         VALUES (?1 || '-1', ?1, 'A', '2026-01-01 00:00:00'), \
                                (?1 || '-2', ?1, 'B', '2026-01-02 00:00:00')",
                        [&uid],
                    )
                    .map_err(yuuka_db::map_sqlite)?;
                    Ok(())
                })
                .await
                .expect("seed row");
        }
        (db, test_db)
    }

    #[tokio::test]
    async fn scans_and_runs_only_due_enabled_users() {
        // alice: enabled, never run → due. bob: enabled but ran 1h ago w/ 24h interval → not due.
        // carol: disabled → excluded by SQL. dave: enabled, ran 25h ago → due.
        let now = at(2026, 7, 8, 12, 0);
        let (db, _dir) = seed(&[
            ("alice", 1, 24, None),
            ("bob", 1, 24, Some("2026-07-08 11:00:00")),
            ("carol", 0, 24, None),
            ("dave", 1, 24, Some("2026-07-07 10:00:00")),
        ])
        .await;
        let runner = Arc::new(RecordingRunner {
            ran: Mutex::new(Vec::new()),
            ok: true,
        });
        let ctx = ctx_with_backup(db, runner.clone());

        process_due_backups(&ctx, &now).await.expect("scan ok");

        let mut ran = runner.ran.lock().unwrap().clone();
        ran.sort();
        assert_eq!(ran, ["alice/alice-1,alice-2", "dave/dave-1,dave-2"]);
    }

    /// 1 つの Bot が失敗しても、送れた Bot は次の間隔まで送り直さない。
    #[tokio::test]
    async fn only_the_failed_bot_is_sent_again() {
        let (db, test_db) = seed(&[("alice", 1, 24, Some("2026-07-07 12:15:00"))]).await;
        test_db.exec(
            "INSERT INTO bot_backup_state (bot_id, last_run_at, failures, retry_at) VALUES \
               ('alice-1', '2026-07-08 12:15:00', 0, NULL), \
               ('alice-2', NULL, 1, '2026-07-08 13:15:00');",
        );
        let runner = Arc::new(RecordingRunner {
            ran: Mutex::new(Vec::new()),
            ok: true,
        });
        let ctx = ctx_with_backup(db, runner.clone());
        for (hour, minute) in [(12, 20), (13, 15)] {
            process_due_backups(&ctx, &at(2026, 7, 8, hour, minute))
                .await
                .expect("scan ok");
        }
        assert_eq!(*runner.ran.lock().unwrap(), ["alice/alice-2"]);
    }

    #[tokio::test]
    async fn one_failure_does_not_stop_scan() {
        let now = at(2026, 7, 8, 12, 0);
        let (db, _dir) = seed(&[("alice", 1, 24, None), ("bob", 1, 24, None)]).await;
        // 失敗ランナーでも両ユーザーが試行される（per-user try/catch）。
        let runner = Arc::new(RecordingRunner {
            ran: Mutex::new(Vec::new()),
            ok: false,
        });
        let ctx = ctx_with_backup(db, runner.clone());

        process_due_backups(&ctx, &now)
            .await
            .expect("scan ok despite failures");
        assert_eq!(runner.ran.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn does_not_run_on_start() {
        assert!(!BackupService.run_on_start());
    }

    #[test]
    fn schedule_is_hourly_at_15() {
        assert!(matches!(
            BackupService.schedule(),
            Schedule::Cron(expr) if expr == "15 * * * *"
        ));
    }
}
