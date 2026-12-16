//! A connect timeout that does not run while the person answers a question.
//!
//! The host key question can take as long as the person needs (`HostKeyVerifier`),
//! so it is not network time. `Pause` records when such a question is open;
//! `run` applies the limit to everything else.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

#[derive(Default)]
struct State {
    /// Question time already finished.
    total: Duration,
    /// When the open question started, if one is open.
    since: Option<Instant>,
}

#[derive(Clone, Default)]
pub(super) struct Pause {
    state: Arc<Mutex<State>>,
    ended: Arc<Notify>,
}

/// Marks a question as open until dropped, also when the future is cancelled.
struct Open<'a>(&'a Pause);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(since) = state.since.take() {
            state.total += since.elapsed();
        }
        drop(state);
        self.0.ended.notify_one();
    }
}

impl Pause {
    /// Run `question`; its duration does not count against `run`'s limit.
    pub(super) async fn during<T>(&self, question: impl Future<Output = T>) -> T {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .since = Some(Instant::now());
        let _open = Open(self);
        question.await
    }

    /// Time left of `limit` after the finished questions, or `None` while one is open.
    fn remaining(&self, limit: Duration, start: Instant) -> Option<Duration> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.since.is_some() {
            return None;
        }
        Some((limit + state.total).saturating_sub(start.elapsed()))
    }

    /// Drive `work` for at most `limit` of time that is not spent in a question.
    /// `None` means the limit ran out.
    pub(super) async fn run<T>(&self, limit: Duration, work: impl Future<Output = T>) -> Option<T> {
        tokio::pin!(work);
        let start = Instant::now();
        loop {
            match self.remaining(limit, start) {
                Some(left) if left.is_zero() => return None,
                Some(left) => {
                    tokio::select! {
                        done = &mut work => return Some(done),
                        () = tokio::time::sleep(left) => {}
                    }
                }
                None => {
                    tokio::select! {
                        done = &mut work => return Some(done),
                        () = self.ended.notified() => {}
                    }
                }
            }
        }
    }
}
