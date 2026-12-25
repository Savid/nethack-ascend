//! Whose turn it is on this machine's cores. A set's copies are asked for all at once, and the first that comes out well ends it: where
//! there are fewer cores than copies, that one comes sooner when a few are played to their ends than when all go on side by side.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::oneshot;

/// Who goes first: the lowest.
pub type Rank = Vec<u32>;

/// So many places, given to whoever waits with the lowest rank.
pub struct Queue(Mutex<State>);

struct State {
    free: usize,
    next: u64,
    waiting: BTreeMap<(Rank, u64), oneshot::Sender<Place>>,
}

/// A place, which goes to the next in line when it is dropped.
pub struct Place(Option<Arc<Queue>>);

impl Queue {
    pub fn new(places: usize) -> Arc<Queue> {
        Arc::new(Queue(Mutex::new(State {
            free: places,
            next: 0,
            waiting: BTreeMap::new(),
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn place(self: &Arc<Self>, rank: Rank) -> Place {
        let turn = {
            let mut state = self.state();
            if state.free > 0 {
                state.free -= 1;
                return Place(Some(self.clone()));
            }
            let (tell, turn) = oneshot::channel();
            state.next += 1;
            let key = (rank, state.next);
            state.waiting.insert(key, tell);
            turn
        };
        // A waiter is let go of only with a place.
        turn.await.unwrap_or(Place(None))
    }

    fn free(self: Arc<Self>) {
        let mut place = Place(Some(self.clone()));
        loop {
            let next = {
                let mut state = self.state();
                let next = state.waiting.pop_first();
                if next.is_none() {
                    state.free += 1;
                    place.0 = None;
                }
                next
            };
            // One that has stopped waiting gives it back.
            let Some((_, tell)) = next else { return };
            match tell.send(place) {
                Ok(()) => return,
                Err(back) => place = back,
            }
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if let Some(queue) = self.0.take() {
            queue.free();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_lowest_rank_goes_first_and_no_place_is_lost() {
        let queue = Queue::new(1);
        let first = queue.place(vec![9]).await;
        let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
        let wait = |rank: Rank| {
            let (queue, tell) = (queue.clone(), tell.clone());
            tokio::spawn(async move {
                let place = queue.place(rank.clone()).await;
                let _ = tell.send(rank);
                drop(place);
            })
        };
        wait(vec![1, 2]);
        wait(vec![2]);
        wait(vec![1, 1]);
        let leaves = wait(vec![0]);
        while queue.state().waiting.len() < 4 {
            tokio::task::yield_now().await;
        }
        leaves.abort();
        let _ = leaves.await;
        drop(first);
        let mut came = Vec::new();
        for _ in 0..3 {
            came.extend(told.recv().await);
        }
        assert_eq!(came, [vec![1, 1], vec![1, 2], vec![2]]);
        let back = async {
            while queue.state().free < 1 {
                tokio::task::yield_now().await;
            }
        };
        let back = tokio::time::timeout(std::time::Duration::from_secs(5), back);
        assert!(back.await.is_ok(), "a place is lost");
    }
}
