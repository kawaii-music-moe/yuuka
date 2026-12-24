//! 裏で取り直す値の、重複の抑止・失敗した後の待ち・無効化の記録。
//!
//! 「期限が切れても前の値を使い、裏で取り直す」キャッシュ（MCP のツール一覧・Google のカレンダー一覧）が
//! 共有する。値そのものは持たない（置き場所が DB とメモリで違うため）。

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// 値ごとの取り直しの記録。プロセスで 1 つを共有し、同じ値の取り直しを同時に 1 本へまとめる。
#[derive(Debug, Default)]
pub struct RefreshGate<K> {
    book: Mutex<HashMap<K, Entry>>,
}

#[derive(Debug, Default)]
struct Entry {
    /// [`RefreshGate::forget`] のたびに進む。
    generation: u64,
    in_flight: bool,
    /// 直近の取り直しが失敗した時刻（成功したら消す）。
    failed_at: Option<Instant>,
}

impl<K: Eq + Hash> RefreshGate<K> {
    fn book(&self) -> MutexGuard<'_, HashMap<K, Entry>> {
        self.book.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 取り直しが動いているか。
    pub fn is_refreshing(&self, key: &K) -> bool {
        self.book().get(key).is_some_and(|entry| entry.in_flight)
    }

    /// 今の世代。取得を始める前と後で違っていたら、その間に [`Self::forget`] されていて結果は古い。
    pub fn generation(&self, key: &K) -> u64 {
        self.book().get(key).map_or(0, |entry| entry.generation)
    }

    /// 取得の前提（連携・認証情報など）が変わったときに呼ぶ。失敗した後の待ちを解いてすぐ取り直せるようにし、
    /// 動いている取り直しは無効にする（[`RefreshTicket::is_current`] が `false` になる）。
    pub fn forget(&self, key: K) {
        let mut book = self.book();
        let entry = book.entry(key).or_default();
        entry.generation += 1;
        entry.in_flight = false;
        entry.failed_at = None;
    }
}

/// 動いている取り直し 1 本分の札。[`Self::finish`] せずに捨てられた（タスクのパニック・取り消し）ときも、
/// 動いている記録を残さず、失敗として扱う。
#[derive(Debug)]
pub struct RefreshTicket<K: Eq + Hash> {
    gate: Arc<RefreshGate<K>>,
    key: K,
    generation: u64,
    settled: bool,
}

impl<K: Eq + Hash + Clone> RefreshTicket<K> {
    /// 取り直しを始めてよければ札を返す。同じ値の取り直しが動いているときと、直近の失敗から `backoff` が
    /// 経っていないときは `None`。
    pub fn acquire(
        gate: &Arc<RefreshGate<K>>,
        key: K,
        backoff: Duration,
        now: Instant,
    ) -> Option<Self> {
        let generation = {
            let mut book = gate.book();
            let entry = book.entry(key.clone()).or_default();
            let backing_off = entry
                .failed_at
                .is_some_and(|at| now.saturating_duration_since(at) < backoff);
            if entry.in_flight || backing_off {
                return None;
            }
            entry.in_flight = true;
            entry.generation
        };
        Some(Self {
            gate: Arc::clone(gate),
            key,
            generation,
            settled: false,
        })
    }
}

impl<K: Eq + Hash> RefreshTicket<K> {
    /// 始めてから [`RefreshGate::forget`] されていないか。`false` なら、取得した値を保存してはいけない。
    pub fn is_current(&self) -> bool {
        self.gate.generation(&self.key) == self.generation
    }

    /// 結果を記録して札を返す。失敗なら、ここから待ち（`backoff`）が始まる。
    pub fn finish(mut self, ok: bool) {
        self.settle(ok);
    }

    fn settle(&mut self, ok: bool) {
        self.settled = true;
        let mut book = self.gate.book();
        // 途中で無効にされていたら、その後に始まった取り直しの記録を書き換えない。
        if let Some(entry) = book.get_mut(&self.key) {
            if entry.generation == self.generation {
                entry.in_flight = false;
                entry.failed_at = (!ok).then(Instant::now);
            }
        }
    }
}

impl<K: Eq + Hash> Drop for RefreshTicket<K> {
    fn drop(&mut self) {
        if !self.settled {
            self.settle(false);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const BACKOFF: Duration = Duration::from_secs(60);

    fn acquire(gate: &Arc<RefreshGate<i64>>, key: i64, now: Instant) -> Option<RefreshTicket<i64>> {
        RefreshTicket::acquire(gate, key, BACKOFF, now)
    }

    #[test]
    fn only_one_refresh_runs_per_key() {
        let gate = Arc::new(RefreshGate::default());
        let now = Instant::now();
        let ticket = acquire(&gate, 1, now).unwrap();
        assert!(gate.is_refreshing(&1));
        assert!(acquire(&gate, 1, now).is_none(), "動いている間は重ねない");
        assert!(acquire(&gate, 2, now).is_some(), "別の値は独立");
        ticket.finish(true);
        assert!(!gate.is_refreshing(&1));
        assert!(
            acquire(&gate, 1, now).is_some(),
            "成功した後はすぐ取り直せる"
        );
    }

    #[test]
    fn a_failure_is_remembered_for_the_backoff() {
        let gate = Arc::new(RefreshGate::default());
        let before = Instant::now();
        acquire(&gate, 1, before).unwrap().finish(false);
        let after = Instant::now();
        assert!(acquire(&gate, 1, after).is_none());
        assert!(acquire(&gate, 1, before + BACKOFF - Duration::from_secs(1)).is_none());
        let retry = acquire(&gate, 1, after + BACKOFF).unwrap();
        // 成功すれば待ちは解ける。
        retry.finish(true);
        assert!(acquire(&gate, 1, after).is_some());
    }

    #[test]
    fn a_dropped_ticket_counts_as_a_failure() {
        let gate = Arc::new(RefreshGate::default());
        drop(acquire(&gate, 1, Instant::now()).unwrap());
        assert!(!gate.is_refreshing(&1));
        let now = Instant::now();
        assert!(acquire(&gate, 1, now).is_none());
        assert!(acquire(&gate, 1, now + BACKOFF).is_some());
    }

    #[test]
    fn forget_clears_the_backoff_and_outdates_the_running_refresh() {
        let gate = Arc::new(RefreshGate::default());
        let now = Instant::now();
        acquire(&gate, 1, now).unwrap().finish(false);
        gate.forget(1);
        let old = acquire(&gate, 1, now).unwrap();
        assert!(old.is_current());
        let generation = gate.generation(&1);

        gate.forget(1);
        assert!(!old.is_current());
        assert_ne!(gate.generation(&1), generation);
        let new = acquire(&gate, 1, now).unwrap();
        // 古い方が後から終わっても、新しい方の記録は変わらない。
        old.finish(false);
        assert!(gate.is_refreshing(&1) && new.is_current());
    }
}
