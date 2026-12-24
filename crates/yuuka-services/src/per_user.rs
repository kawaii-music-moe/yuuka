//! 利用者ごとの定期処理を、上限つきで並行に進める（定期報告・マクロ・メールで共用）。
//!
//! 1 人の処理が遅くても、ほかの人の分を待たせない。同じ利用者の分は、渡した順に 1 件ずつ進める。1 件が
//! panic しても、同じ利用者の続きも含めて残りを続ける。全部が終わるまで戻らないので、呼び出し側の周期が
//! 重なることは無い。

use std::collections::{HashMap, VecDeque};
use std::future::Future;

use tokio::task::{Id, JoinSet};

/// 同時に進める利用者の数。どの処理も外部（Gemini・Google・Discord）の応答を待つ時間がほとんどなので、
/// 少し重ねるだけで待ちが減る。増やしすぎると、メモリと書き込みの順番待ちに響く。
const MAX_USERS: usize = 4;

/// `items` を利用者ごと（`user_of`）に分け、[`MAX_USERS`] 人まで並行に `run` へ渡す。
///
/// `what` は panic したときのログに出す処理の名前。
pub async fn for_each_user<T, F, Fut>(
    what: &'static str,
    items: Vec<T>,
    user_of: fn(&T) -> &str,
    run: F,
) where
    T: Send,
    F: Fn(T) -> Fut + Send,
    Fut: Future<Output = ()> + Send + 'static,
{
    let mut waiting = split_by_user(items, user_of);
    let mut running = JoinSet::new();
    let mut rest: HashMap<Id, VecDeque<T>> = HashMap::new();
    loop {
        while running.len() < MAX_USERS {
            let Some(mut queue) = waiting.pop_front() else {
                break;
            };
            if let Some(item) = queue.pop_front() {
                rest.insert(running.spawn(run(item)).id(), queue);
            }
        }
        let id = match running.join_next_with_id().await {
            None => break,
            Some(Ok((id, ()))) => id,
            Some(Err(error)) => {
                tracing::error!(what, %error, "❌ 定期処理の 1 件が異常終了しました（残りは続けます）");
                error.id()
            }
        };
        // 続きは列の最後へ回す（件数の多い人が枠を占めない）。
        if let Some(queue) = rest.remove(&id).filter(|queue| !queue.is_empty()) {
            waiting.push_back(queue);
        }
    }
}

/// 利用者ごとの列に分ける。人の順も、同じ人の中の順も、元の並びのまま。
fn split_by_user<T>(items: Vec<T>, user_of: fn(&T) -> &str) -> VecDeque<VecDeque<T>> {
    let mut queues: VecDeque<VecDeque<T>> = VecDeque::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    for item in items {
        let position = *positions
            .entry(user_of(&item).to_owned())
            .or_insert(queues.len());
        match queues.get_mut(position) {
            Some(queue) => queue.push_back(item),
            None => queues.push_back(VecDeque::from([item])),
        }
    }
    queues
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use tokio::sync::Notify;

    use super::*;

    type Item = (&'static str, u32);

    fn user_of(item: &Item) -> &str {
        item.0
    }

    #[tokio::test]
    async fn keeps_order_within_a_user_and_survives_a_panic() {
        let done = Arc::new(Mutex::new(Vec::new()));
        let log = done.clone();
        let items = vec![("a", 1), ("b", 1), ("a", 2), ("a", 3), ("b", 2)];
        for_each_user("test", items, user_of, move |item: Item| {
            let log = log.clone();
            async move {
                tokio::task::yield_now().await;
                assert_ne!(item, ("a", 2), "この 1 件だけ失敗する");
                log.lock().unwrap().push(item);
            }
        })
        .await;

        let of = |user: &str| -> Vec<u32> {
            let done = done.lock().unwrap();
            done.iter().filter(|i| i.0 == user).map(|i| i.1).collect()
        };
        assert_eq!(of("a"), [1, 3]);
        assert_eq!(of("b"), [1, 2]);
    }

    #[tokio::test]
    async fn a_slow_user_does_not_block_others() {
        // a は b が終わるまで終わらない。1 人ずつ順に回すと、ここで止まる。
        let b_done = Arc::new(Notify::new());
        let signal = b_done.clone();
        let work = for_each_user(
            "test",
            vec![("a", 1), ("b", 1)],
            user_of,
            move |item: Item| {
                let signal = signal.clone();
                async move {
                    if item.0 == "a" {
                        signal.notified().await;
                    } else {
                        signal.notify_one();
                    }
                }
            },
        );
        tokio::time::timeout(Duration::from_secs(5), work)
            .await
            .expect("a が b を待たせない");
    }

    #[tokio::test]
    async fn never_runs_more_than_the_limit() {
        let (now, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (running, highest) = (now.clone(), peak.clone());
        let users = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"];
        let items: Vec<Item> = users.iter().map(|user| (*user, 0)).collect();
        for_each_user("test", items, user_of, move |_: Item| {
            let (running, highest) = (running.clone(), highest.clone());
            async move {
                highest.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                tokio::task::yield_now().await;
                running.fetch_sub(1, Ordering::SeqCst);
            }
        })
        .await;
        assert_eq!(now.load(Ordering::SeqCst), 0);
        assert_eq!(peak.load(Ordering::SeqCst), MAX_USERS);
    }
}
