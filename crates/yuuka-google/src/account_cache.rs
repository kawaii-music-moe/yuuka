//! Google アカウントごとに覚えておくもの（アクセストークンと、書き込み可能なカレンダーの一覧）。
//!
//! 連携し直したら両方を捨て、捨てる前に始めた取得の結果は、後から届いても受け取らない（[`RefreshGate`] の世代で
//! 見分ける）。カレンダーの一覧は、期限が切れても前のものを使いながら裏で取り直せる
//! （[`AccountCache::calendars_now`]）。返答の前に Google を待たないため。

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use yuuka_core::refresh::{RefreshGate, RefreshTicket};

use crate::ports::{CalendarSummary, GoogleError};

/// アクセストークンの使い回し期間（Google の有効期限 1 時間より短く取る）。
const ACCESS_TOKEN_TTL: Duration = Duration::from_secs(50 * 60);
/// カレンダーの一覧を新しいとみなす期間。
const CALENDARS_TTL: Duration = Duration::from_secs(5 * 60);
/// カレンダーの一覧の取り直しに失敗してから、次に試すまでの時間。
const CALENDARS_RETRY_AFTER: Duration = Duration::from_secs(60);

type Cached<T> = Mutex<HashMap<i64, (T, Instant)>>;

fn lock<T>(cached: &Cached<T>) -> MutexGuard<'_, HashMap<i64, (T, Instant)>> {
    cached.lock().unwrap_or_else(PoisonError::into_inner)
}

/// アカウントごとのキャッシュ。裏で取り直すタスクと共有するので `Arc` で持つ。
pub(crate) struct AccountCache {
    access_tokens: Cached<String>,
    calendars: Cached<Vec<CalendarSummary>>,
    calendars_ttl: Duration,
    gate: Arc<RefreshGate<i64>>,
}

impl AccountCache {
    pub(crate) fn new() -> Self {
        Self::with_calendars_ttl(CALENDARS_TTL)
    }

    fn with_calendars_ttl(calendars_ttl: Duration) -> Self {
        Self {
            access_tokens: Mutex::default(),
            calendars: Mutex::default(),
            calendars_ttl,
            gate: Arc::default(),
        }
    }

    /// 取得を始める前に控える世代。結果を保存するときに渡す。
    pub(crate) fn generation(&self, account_id: i64) -> u64 {
        self.gate.generation(&account_id)
    }

    pub(crate) fn access_token(&self, account_id: i64) -> Option<String> {
        lock(&self.access_tokens)
            .get(&account_id)
            .filter(|(_, fetched)| fetched.elapsed() < ACCESS_TOKEN_TTL)
            .map(|(token, _)| token.clone())
    }

    /// 取得したアクセストークンを覚える（`generation` を控えた後に連携し直されていたら捨てる）。
    pub(crate) fn store_access_token(&self, account_id: i64, generation: u64, token: &str) {
        self.store(
            &self.access_tokens,
            account_id,
            generation,
            token.to_owned(),
        );
    }

    pub(crate) fn forget_access_token(&self, account_id: i64) {
        lock(&self.access_tokens).remove(&account_id);
    }

    /// 期限内のカレンダーの一覧。
    pub(crate) fn fresh_calendars(&self, account_id: i64) -> Option<Vec<CalendarSummary>> {
        lock(&self.calendars)
            .get(&account_id)
            .filter(|(_, fetched)| fetched.elapsed() < self.calendars_ttl)
            .map(|(calendars, _)| calendars.clone())
    }

    /// 取得したカレンダーの一覧を覚える（`generation` を控えた後に連携し直されていたら捨てる）。
    pub(crate) fn store_calendars(
        &self,
        account_id: i64,
        generation: u64,
        calendars: &[CalendarSummary],
    ) {
        self.store(&self.calendars, account_id, generation, calendars.to_vec());
    }

    /// 世代の確認と書き込みを `cached` のロックの中で行う。[`Self::invalidate`] は世代を進めてから消すので、
    /// どの順で重なっても古い値は残らない。
    fn store<T>(&self, cached: &Cached<T>, account_id: i64, generation: u64, value: T) {
        let mut entries = lock(cached);
        if self.generation(account_id) == generation {
            entries.insert(account_id, (value, Instant::now()));
        }
    }

    /// 連携し直した・解除したアカウントの記憶を、すべて捨てる。
    pub(crate) fn invalidate(&self, account_id: i64) {
        self.gate.forget(account_id);
        self.forget_access_token(account_id);
        lock(&self.calendars).remove(&account_id);
    }

    /// カレンダーの一覧を、Google の応答を待たずに返す。
    ///
    /// 期限が切れていれば前の一覧を返し、`fetch` を裏で動かして次から使う。一度も取れていないときだけ
    /// `first_wait` まで待つ（間に合わなければ空。取得は裏で続く）。失敗した後は [`CALENDARS_RETRY_AFTER`] の間
    /// 取りに行かない。
    pub(crate) async fn calendars_now(
        self: &Arc<Self>,
        account_id: i64,
        first_wait: Duration,
        fetch: impl Future<Output = Result<Vec<CalendarSummary>, GoogleError>> + Send + 'static,
    ) -> Vec<CalendarSummary> {
        if let Some(calendars) = self.fresh_calendars(account_id) {
            return calendars;
        }
        let ticket = RefreshTicket::acquire(
            &self.gate,
            account_id,
            CALENDARS_RETRY_AFTER,
            Instant::now(),
        );
        let refresh = ticket.map(|ticket| {
            let cache = Arc::clone(self);
            tokio::spawn(async move { cache.refresh_calendars(account_id, ticket, fetch).await })
        });
        let previous = lock(&self.calendars)
            .get(&account_id)
            .map(|(calendars, _)| calendars.clone());
        if let Some(previous) = previous {
            return previous;
        }
        let Some(refresh) = refresh else {
            return Vec::new();
        };
        match tokio::time::timeout(first_wait, refresh).await {
            Ok(Ok(calendars)) => calendars.unwrap_or_default(),
            Ok(Err(e)) => {
                tracing::warn!(account_id, error = %e, "Google カレンダーの一覧の取得が異常終了しました");
                Vec::new()
            }
            Err(_) => {
                tracing::info!(
                    account_id,
                    "Google カレンダーの一覧の初回の取得が間に合いませんでした（裏で続け、次から使います）"
                );
                Vec::new()
            }
        }
    }

    /// `fetch` の結果を覚えて返す（失敗は `None`）。
    async fn refresh_calendars(
        &self,
        account_id: i64,
        ticket: RefreshTicket<i64>,
        fetch: impl Future<Output = Result<Vec<CalendarSummary>, GoogleError>> + Send,
    ) -> Option<Vec<CalendarSummary>> {
        let generation = self.generation(account_id);
        let result = fetch.await;
        match &result {
            Ok(calendars) => self.store_calendars(account_id, generation, calendars),
            // 連携が切れた・消えたのに前の一覧を見せると、書き込めないカレンダーを選ばせてしまう。
            Err(GoogleError::InvalidGrant | GoogleError::NotConfigured) => {
                self.store_calendars(account_id, generation, &[]);
            }
            Err(e) => {
                tracing::warn!(
                    account_id,
                    error = ?e,
                    "Google カレンダーの一覧を取り直せませんでした（前の一覧を使い、しばらく試しません）"
                );
            }
        }
        ticket.finish(result.is_ok());
        result.ok()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const ACCOUNT: i64 = 1;
    const WAIT: Duration = Duration::from_millis(50);

    fn calendars(name: &str) -> Vec<CalendarSummary> {
        vec![CalendarSummary {
            id: format!("{name}@example.com"),
            summary: name.to_owned(),
        }]
    }

    /// 覚えた一覧がすぐ期限切れになるキャッシュ（`old` を覚えた状態）。
    fn expired() -> Arc<AccountCache> {
        let cache = Arc::new(AccountCache::with_calendars_ttl(Duration::ZERO));
        cache.store_calendars(ACCOUNT, 0, &calendars("old"));
        cache
    }

    async fn wait_idle(cache: &AccountCache) {
        while cache.gate.is_refreshing(&ACCOUNT) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test]
    async fn a_fresh_list_is_used_without_fetching() {
        let cache = Arc::new(AccountCache::new());
        cache.store_calendars(ACCOUNT, 0, &calendars("a"));
        let got = cache
            .calendars_now(ACCOUNT, WAIT, std::future::pending())
            .await;
        assert_eq!(got, calendars("a"));
        assert!(!cache.gate.is_refreshing(&ACCOUNT));
    }

    #[tokio::test]
    async fn an_expired_list_is_served_while_refreshing_behind() {
        let cache = expired();
        // Google が応答しなくても待たない。
        let got = tokio::time::timeout(
            Duration::from_secs(5),
            cache.calendars_now(ACCOUNT, Duration::from_secs(60), std::future::pending()),
        )
        .await
        .unwrap();
        assert_eq!(got, calendars("old"));

        let cache = expired();
        let fetch = async { Ok(calendars("new")) };
        assert_eq!(
            cache.calendars_now(ACCOUNT, WAIT, fetch).await,
            calendars("old")
        );
        wait_idle(&cache).await;
        assert_eq!(
            cache
                .calendars_now(ACCOUNT, WAIT, std::future::pending())
                .await,
            calendars("new")
        );
    }

    #[tokio::test]
    async fn the_first_fetch_is_waited_for_only_briefly() {
        let cache = Arc::new(AccountCache::new());
        let fetch = async { Ok(calendars("a")) };
        assert_eq!(
            cache
                .calendars_now(ACCOUNT, Duration::from_secs(5), fetch)
                .await,
            calendars("a")
        );

        let cache = Arc::new(AccountCache::new());
        let got = tokio::time::timeout(
            Duration::from_secs(5),
            cache.calendars_now(ACCOUNT, WAIT, std::future::pending()),
        )
        .await
        .unwrap();
        assert!(got.is_empty());
        assert!(cache.gate.is_refreshing(&ACCOUNT), "取得は裏で続く");
    }

    #[tokio::test]
    async fn a_failure_is_not_retried_right_away() {
        let cache = expired();
        let calls = Arc::new(AtomicUsize::new(0));
        for _ in 0..3 {
            let calls = Arc::clone(&calls);
            let fetch = async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Err(GoogleError::Upstream("timeout".to_owned()))
            };
            assert_eq!(
                cache.calendars_now(ACCOUNT, WAIT, fetch).await,
                calendars("old")
            );
            wait_idle(&cache).await;
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_broken_link_drops_the_previous_list() {
        let cache = expired();
        let fetch = async { Err(GoogleError::InvalidGrant) };
        assert_eq!(
            cache.calendars_now(ACCOUNT, WAIT, fetch).await,
            calendars("old")
        );
        wait_idle(&cache).await;
        assert!(cache
            .calendars_now(ACCOUNT, WAIT, std::future::pending())
            .await
            .is_empty());
    }

    #[tokio::test]
    async fn relinking_drops_everything_including_results_still_on_the_way() {
        let cache = expired();
        cache.store_access_token(ACCOUNT, 0, "old-token");
        let (send, receive) = tokio::sync::oneshot::channel::<()>();
        let fetch = async move {
            let _ = receive.await;
            Ok(calendars("before relinking"))
        };
        assert_eq!(
            cache.calendars_now(ACCOUNT, WAIT, fetch).await,
            calendars("old")
        );
        // 裏のタスクが取得を始めてから、連携し直す。
        tokio::time::sleep(WAIT).await;
        let before = cache.generation(ACCOUNT);
        cache.invalidate(ACCOUNT);
        assert_eq!(cache.access_token(ACCOUNT), None);
        assert!(lock(&cache.calendars).is_empty());

        send.send(()).unwrap();
        cache.store_access_token(ACCOUNT, before, "old-token");
        tokio::time::sleep(WAIT).await;
        assert_eq!(cache.access_token(ACCOUNT), None);
        assert!(lock(&cache.calendars).is_empty());

        // 連携し直した後は、待ちなしで取り直せる。
        let fetch = async { Ok(calendars("after relinking")) };
        assert_eq!(
            cache
                .calendars_now(ACCOUNT, Duration::from_secs(5), fetch)
                .await,
            calendars("after relinking")
        );
    }
}
