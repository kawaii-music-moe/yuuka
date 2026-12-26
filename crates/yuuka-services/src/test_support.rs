//! テスト用ヘルパ: 一時 Db とサービスコンテキストを作る。

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use yuuka_test_support::TestDb;
use yuuka_web::Db;

use crate::backup::BackupRunner;
use crate::context::ServiceContext;
use crate::metrics::MetricsRegistry;
use crate::notifier::{Notification, Notifier, NullNotifier};
use crate::turn::{NullPlaybookRunner, PlaybookRunner};

/// 実マイグレーションだけで作り、`users` の利用者を登録した一時 DB。返す [`TestDb`] は生存させておくこと
/// （drop でファイル削除）。
pub fn seeded_db(users: &[&str]) -> (Db, TestDb) {
    let test_db = TestDb::migrated();
    test_db.seed_users(users);
    (test_db.db(), test_db)
}

/// `NullNotifier`（配信不可＝false）付きコンテキスト。
pub fn ctx_null(db: Db) -> ServiceContext {
    ServiceContext::new(
        db,
        Arc::new(NullNotifier),
        Arc::new(MetricsRegistry::new()),
        Arc::new(NullPlaybookRunner),
    )
}

/// 任意の notifier 付きコンテキスト。
pub fn ctx_with(db: Db, notifier: Arc<dyn Notifier>) -> ServiceContext {
    ServiceContext::new(
        db,
        notifier,
        Arc::new(MetricsRegistry::new()),
        Arc::new(NullPlaybookRunner),
    )
}

/// 任意の notifier + playbook runner 付きコンテキスト（playbook スケジュールのテスト用）。
pub fn ctx_full(
    db: Db,
    notifier: Arc<dyn Notifier>,
    playbook_runner: Arc<dyn PlaybookRunner>,
) -> ServiceContext {
    ServiceContext::new(
        db,
        notifier,
        Arc::new(MetricsRegistry::new()),
        playbook_runner,
    )
}

/// 任意の [`BackupRunner`] 付きコンテキスト（バックアップ定期実行のテスト用）。
pub fn ctx_with_backup(db: Db, backup: Arc<dyn BackupRunner>) -> ServiceContext {
    ServiceContext::new(
        db,
        Arc::new(NullNotifier),
        Arc::new(MetricsRegistry::new()),
        Arc::new(NullPlaybookRunner),
    )
    .with_backup(backup)
}

/// 送信を記録するテスト用 notifier（`succeed` で成功/失敗を切り替える）。
pub struct RecordingNotifier {
    pub sent: Mutex<Vec<Notification>>,
    pub succeed: bool,
}

impl RecordingNotifier {
    /// 成功/失敗を指定して作る。
    pub fn new(succeed: bool) -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
            succeed,
        }
    }

    /// 記録済み送信件数。
    pub fn count(&self) -> usize {
        self.sent.lock().expect("lock").len()
    }
}

#[async_trait]
impl Notifier for RecordingNotifier {
    async fn send(&self, notification: Notification) -> bool {
        self.sent.lock().expect("lock").push(notification);
        self.succeed
    }
}
