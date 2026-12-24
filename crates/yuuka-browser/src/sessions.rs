//! 利用者ごとに 1 つのセッションの置き場。使っていないものを終わらせる判断もここに持つ。
//!
//! 終わらせる間もロックを取ったままにし、終わってから置き場から外す。同じ利用者の次の操作は、
//! 終わるのを待ってから新しく始まる（同じプロファイルを 2 つのブラウザで開かない）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;

/// 操作する間だけロックを取るセッション。
pub(crate) type Shared<S> = Arc<tokio::sync::Mutex<S>>;

/// 置き場に入れるもの。
#[async_trait]
pub(crate) trait UserSession: Send {
    /// 最後に使った時刻。
    fn last_used(&self) -> Instant;

    /// 終わらせる。すでに終わっていれば何もしない。
    async fn end(&mut self);
}

pub(crate) struct SessionMap<S> {
    sessions: Mutex<HashMap<String, Shared<S>>>,
}

impl<S> Default for SessionMap<S> {
    fn default() -> Self {
        Self {
            sessions: Mutex::new(HashMap::new()),
        }
    }
}

impl<S: UserSession> SessionMap<S> {
    /// std Mutex を poison 耐性で取る（.await を跨がない・短時間のみ保持）。
    fn map(&self) -> MutexGuard<'_, HashMap<String, Shared<S>>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn get(&self, user: &str) -> Option<Shared<S>> {
        self.map().get(user).map(Arc::clone)
    }

    pub(crate) fn insert(&self, user: &str, session: S) -> Shared<S> {
        let shared = Arc::new(tokio::sync::Mutex::new(session));
        self.map().insert(user.to_owned(), Arc::clone(&shared));
        shared
    }

    /// `shared` を終わらせて置き場から外す。操作中なら、済むのを待つ。
    pub(crate) async fn end(&self, user: &str, shared: &Shared<S>) {
        let mut session = shared.lock().await;
        self.end_locked(user, shared, &mut session).await;
    }

    /// `idle` 以上使っていないものを終わらせ、その数を返す。操作中のものには触らない。
    pub(crate) async fn end_idle(&self, idle: Duration) -> usize {
        let users: Vec<String> = self.map().keys().cloned().collect();
        let mut ended = 0;
        for user in users {
            let Some(shared) = self.get(&user) else {
                continue;
            };
            let Ok(mut session) = shared.try_lock() else {
                continue;
            };
            if session.last_used().elapsed() < idle {
                continue;
            }
            self.end_locked(&user, &shared, &mut session).await;
            ended += 1;
        }
        ended
    }

    async fn end_locked(&self, user: &str, shared: &Shared<S>, session: &mut S) {
        session.end().await;
        let mut map = self.map();
        // すでに新しいものへ替わっていたら、そちらは残す。
        if map
            .get(user)
            .is_some_and(|current| Arc::ptr_eq(current, shared))
        {
            map.remove(user);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::sync::{OwnedSemaphorePermit, Semaphore};

    use super::*;

    /// 同時起動数の枠を 1 つ持つ、偽のセッション。
    struct Fake {
        last_used: Instant,
        ended: Arc<AtomicUsize>,
        _slot: OwnedSemaphorePermit,
    }

    #[async_trait]
    impl UserSession for Fake {
        fn last_used(&self) -> Instant {
            self.last_used
        }

        async fn end(&mut self) {
            self.ended.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Fixture {
        slots: Arc<Semaphore>,
        ended: Arc<AtomicUsize>,
        sessions: SessionMap<Fake>,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                slots: Arc::new(Semaphore::new(2)),
                ended: Arc::new(AtomicUsize::new(0)),
                sessions: SessionMap::default(),
            }
        }

        fn open(&self, user: &str) -> Shared<Fake> {
            let slot = Arc::clone(&self.slots).try_acquire_owned().unwrap();
            self.sessions.insert(
                user,
                Fake {
                    last_used: Instant::now(),
                    ended: Arc::clone(&self.ended),
                    _slot: slot,
                },
            )
        }

        fn ended(&self) -> usize {
            self.ended.load(Ordering::SeqCst)
        }
    }

    #[tokio::test]
    async fn idle_sessions_end_and_give_their_slot_back() {
        let f = Fixture::new();
        drop(f.open("a"));
        drop(f.open("b"));
        assert_eq!(f.slots.available_permits(), 0);

        // まだ使ったばかり。
        assert_eq!(f.sessions.end_idle(Duration::from_secs(3600)).await, 0);
        assert_eq!(f.slots.available_permits(), 0);

        assert_eq!(f.sessions.end_idle(Duration::ZERO).await, 2);
        assert_eq!(f.ended(), 2);
        assert_eq!(f.slots.available_permits(), 2);
        assert!(f.sessions.get("a").is_none());
    }

    #[tokio::test]
    async fn sessions_in_use_are_left_alone() {
        let f = Fixture::new();
        let shared = f.open("a");
        let working = shared.lock().await;
        assert_eq!(f.sessions.end_idle(Duration::ZERO).await, 0);
        assert_eq!(f.ended(), 0);
        assert!(f.sessions.get("a").is_some());

        drop(working);
        assert_eq!(f.sessions.end_idle(Duration::ZERO).await, 1);
    }

    #[tokio::test]
    async fn ending_an_old_session_keeps_the_one_that_replaced_it() {
        let f = Fixture::new();
        let old = f.open("a");
        let new = f.open("a");
        f.sessions.end("a", &old).await;
        assert!(Arc::ptr_eq(&f.sessions.get("a").unwrap(), &new));

        f.sessions.end("a", &new).await;
        assert!(f.sessions.get("a").is_none());
        assert_eq!(f.ended(), 2);
    }
}
