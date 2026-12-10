//! Once a chain has exited, the join drops the chains that only read and lie wholly after it in
//! the program: sequential code never runs them, and nothing uses what they read. A chain that
//! writes is still run to its end, and a chain before the exit is still awaited.

use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = future.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

/// Pending `n` times, counting its polls in `polls`, then ready. Sets `dropped` if dropped
/// before it is ready.
struct Slow<'a> {
    n: usize,
    polls: &'a Cell<usize>,
    dropped: &'a Cell<bool>,
}

impl Future for Slow<'_> {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        self.polls.set(self.polls.get() + 1);
        if self.n == 0 {
            Poll::Ready(())
        } else {
            self.n -= 1;
            Poll::Pending
        }
    }
}

impl Drop for Slow<'_> {
    fn drop(&mut self) {
        if self.n > 0 {
            self.dropped.set(true);
        }
    }
}

struct Split {
    polls: Cell<usize>,
    dropped: Cell<bool>,
    writes: Cell<usize>,
}

impl Split {
    fn new() -> Self {
        Split {
            polls: Cell::new(0),
            dropped: Cell::new(false),
            writes: Cell::new(0),
        }
    }

    async fn guard(&self, split: u64) -> Result<u64, String> {
        if split == 0 {
            Err("split already deleted".into())
        } else {
            Ok(split)
        }
    }

    /// A slow read: 1000 polls.
    async fn leaf_search(&self, split: u64) -> Result<u64, String> {
        Slow {
            n: 1000,
            polls: &self.polls,
            dropped: &self.dropped,
        }
        .await;
        Ok(split * 10)
    }

    /// A slow write: 1000 polls.
    async fn record(&self, split: u64) -> Result<u64, String> {
        Slow {
            n: 1000,
            polls: &self.polls,
            dropped: &self.dropped,
        }
        .await;
        self.writes.set(self.writes.get() + 1);
        Ok(split)
    }
}

#[psync::graph(effects(read(guard, leaf_search)))]
async fn plan(s: &Split, split: u64) -> Result<u64, String> {
    let ok = s.guard(split).await?;
    let hits = s.leaf_search(split).await?;
    Ok(ok + hits)
}

#[test]
fn a_read_after_an_exit_is_dropped() {
    let s = Split::new();
    assert_eq!(block_on(plan(&s, 0)), Err("split already deleted".into()));
    assert!(s.dropped.get(), "the leaf search was awaited to its end");
    assert!(
        s.polls.get() < 10,
        "{} polls of the leaf search",
        s.polls.get()
    );
}

#[test]
fn without_an_exit_the_read_runs_to_its_end() {
    let s = Split::new();
    assert_eq!(block_on(plan(&s, 2)), Ok(22));
    assert!(!s.dropped.get());
    assert_eq!(s.polls.get(), 1001);
}

#[psync::graph(effects(read(guard), write(record)))]
async fn plan_and_record(s: &Split, log: &Split, split: u64) -> Result<u64, String> {
    let ok = s.guard(split).await?;
    #[psync::speculate]
    let recorded = log.record(split).await?;
    Ok(ok + recorded)
}

#[test]
fn a_write_after_an_exit_runs_to_its_end() {
    let (s, log) = (Split::new(), Split::new());
    assert_eq!(
        block_on(plan_and_record(&s, &log, 0)),
        Err("split already deleted".into())
    );
    assert!(!log.dropped.get(), "a speculated write was dropped halfway");
    assert_eq!(log.writes.get(), 1);
}

#[psync::graph(effects(read(guard, leaf_search)))]
async fn search_then_guard(s: &Split, split: u64) -> Result<u64, String> {
    let hits = s.leaf_search(split).await?;
    let ok = s.guard(split).await?;
    Ok(ok + hits)
}

#[test]
fn a_read_before_the_exit_is_awaited() {
    let s = Split::new();
    assert_eq!(
        block_on(search_then_guard(&s, 0)),
        Err("split already deleted".into())
    );
    assert!(!s.dropped.get());
    assert_eq!(s.polls.get(), 1001);
}
