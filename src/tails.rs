//! Phase II in async code: after each chain's last await, its synchronous tail runs on a thread.
//!
//! The join `#[psync::graph]` generates for an async function polls its chains in one task, so
//! once their I/O has overlapped, the CPU work after it runs one chain at a time. A [`Tailed`]
//! branch splits a chain into its *head*, the future up to its last await, and its *tail*, the
//! synchronous rest. [`join_tailed`] polls the heads, and on each poll runs the tails whose heads
//! finished during that poll together, with [`par_run`](crate::__private::par_run): the first on
//! the polling thread, the others on the pool.
//!
//! **Why within the poll.** A tail borrows what its chain borrows. Handing it to a worker and
//! returning `Pending` would let the worker use those borrows after the join's future is leaked
//! with `mem::forget` and the borrowed frame is gone (the "scoped task" problem, which no `Drop`
//! can fix). `par_run` returns only when every tail it was given has finished, so no borrow
//! outlives the poll that lent it.
//!
//! **Never slower than one task, but for the handoff.** One task runs each chain's tail during the
//! poll in which its head finished, one tail after another. `join_tailed` runs the same tails in
//! the same poll, side by side. A tail whose head finished early is not held back for a head that
//! finishes late: it runs in its own poll, as it would in one task, while the late head's I/O is
//! still pending. The cost is the pool's handoff, about 10 µs per extra tail, which is why
//! generated code uses it only for chains marked `#[psync::par]`, as Phase II does for CPU work.
//!
//! **What it does not change.** The tails of one poll are the tails of different chains, which
//! psync already proved independent; running them on threads adds Phase II's hazards (`Send`,
//! thread-locals, panics) and Phase II's answers to them, nothing else. Every head still runs on
//! the polling task, so a head may hold `!Send` state across its awaits; only the values it
//! hands to its tail cross a thread.
extern crate std;

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll};

/// One branch of a [`join_tailed`]: an async head, then a synchronous tail.
pub trait TailBranch {
    /// Poll the head if it has not finished. Returns true when the head finished during this
    /// call and its tail now waits to run.
    fn poll_head(&mut self, cx: &mut Context<'_>) -> bool;
    /// The tail, to run as a job of [`par_run`](crate::__private::par_run). Called once, after
    /// [`poll_head`](TailBranch::poll_head) returned true.
    fn tail(&mut self) -> &mut (dyn RunTail + Send);
    /// Whether the branch has finished: its head, and its tail if the head handed it values.
    fn finished(&self) -> bool;
}

enum Stage<X, F, R> {
    Waiting(F),
    Ready(X, F),
    Done(Option<R>),
    Taken,
}

/// The part of a [`Tailed`] that crosses a thread: the tail and what it is handed.
struct TailCell<X, F, R>(Stage<X, F, R>);

impl<X, F: FnOnce(X) -> R, R> TailCell<X, F, R> {
    fn run_once(&mut self) {
        if let Stage::Ready(x, f) = core::mem::replace(&mut self.0, Stage::Taken) {
            self.0 = Stage::Done(Some(f(x)));
        }
    }
}

/// A chain split at its last await. The head's `None` means the chain stopped at a recorded exit:
/// the tail is skipped, as sequential code would skip it, and the branch's output is `None`.
pub struct Tailed<H: Future, X, F, R> {
    head: Option<Pin<Box<H>>>,
    cell: TailCell<X, F, R>,
}

/// A [`Tailed`] branch of `head`, followed by `tail`.
pub fn tailed<H, X, F, R>(head: H, tail: F) -> Tailed<H, X, F, R>
where
    H: Future<Output = Option<X>>,
    F: FnOnce(X) -> R,
{
    Tailed {
        head: Some(Box::pin(head)),
        cell: TailCell(Stage::Waiting(tail)),
    }
}

impl<H, X, F, R> Tailed<H, X, F, R>
where
    H: Future<Output = Option<X>>,
{
    /// The tail's result: `None` if the head stopped at an exit. Call after the join.
    pub fn take(&mut self) -> Option<R> {
        match core::mem::replace(&mut self.cell.0, Stage::Taken) {
            Stage::Done(r) => r,
            _ => panic!("psync: a tailed branch was taken before it finished"),
        }
    }
}

impl<H, X, F, R> TailBranch for Tailed<H, X, F, R>
where
    H: Future<Output = Option<X>>,
    X: Send,
    F: FnOnce(X) -> R + Send,
    R: Send,
{
    fn poll_head(&mut self, cx: &mut Context<'_>) -> bool {
        let Some(head) = self.head.as_mut() else {
            return false;
        };
        let Poll::Ready(out) = head.as_mut().poll(cx) else {
            return false;
        };
        self.head = None;
        let Stage::Waiting(f) = core::mem::replace(&mut self.cell.0, Stage::Taken) else {
            unreachable!("psync: a head finished twice");
        };
        match out {
            Some(x) => {
                self.cell.0 = Stage::Ready(x, f);
                true
            }
            None => {
                self.cell.0 = Stage::Done(None);
                false
            }
        }
    }

    fn tail(&mut self) -> &mut (dyn RunTail + Send) {
        // Only the cell crosses a thread; the head stays with the polling task.
        &mut self.cell
    }

    fn finished(&self) -> bool {
        matches!(self.cell.0, Stage::Done(_) | Stage::Taken)
    }
}

/// A tail waiting to run: the part of a branch that crosses a thread.
pub trait RunTail {
    /// Run the tail on what its head handed it, keeping the result for the branch.
    fn run(&mut self);
}

impl<X, F: FnOnce(X) -> R, R> RunTail for TailCell<X, F, R> {
    fn run(&mut self) {
        self.run_once()
    }
}

/// Poll every branch's head until all branches have finished. On each poll, the tails whose heads
/// finished during it run together, with [`par_run`](crate::__private::par_run), before the poll
/// returns.
pub async fn join_tailed(branches: &mut [&mut dyn TailBranch]) {
    core::future::poll_fn(|cx| {
        let mut ready = Vec::new();
        for (i, b) in branches.iter_mut().enumerate() {
            if b.poll_head(cx) {
                ready.push(i);
            }
        }
        if !ready.is_empty() {
            let mut cells: Vec<&mut (dyn RunTail + Send)> = Vec::with_capacity(ready.len());
            for (i, b) in branches.iter_mut().enumerate() {
                if ready.contains(&i) {
                    cells.push(b.tail());
                }
            }
            let mut jobs: Vec<_> = cells.into_iter().map(|c| move || c.run()).collect();
            let mut jobs: Vec<&mut (dyn FnMut() + Send)> = jobs
                .iter_mut()
                .map(|j| j as &mut (dyn FnMut() + Send))
                .collect();
            crate::__private::par_run(&mut jobs);
        }
        if branches.iter().all(|b| b.finished()) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use core::task::Waker;
    use std::time::{Duration, Instant};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = core::pin::pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(v) = future.as_mut().poll(&mut cx) {
                return v;
            }
        }
    }

    /// Pending until `flag` is set, or `Err` after two seconds.
    async fn until(flag: &AtomicBool) -> Result<(), ()> {
        let start = Instant::now();
        core::future::poll_fn(|_| {
            if flag.load(Ordering::Acquire) {
                Poll::Ready(Ok(()))
            } else if start.elapsed() > Duration::from_secs(2) {
                Poll::Ready(Err(()))
            } else {
                Poll::Pending
            }
        })
        .await
    }

    /// True if `n` callers are inside at once before two seconds pass.
    fn rendezvous(inside: &AtomicUsize, n: usize) -> bool {
        inside.fetch_add(1, Ordering::AcqRel);
        let start = Instant::now();
        while inside.load(Ordering::Acquire) < n {
            if start.elapsed() > Duration::from_secs(2) {
                return false;
            }
            std::thread::yield_now();
        }
        true
    }

    #[test]
    fn tails_of_one_poll_run_side_by_side_and_borrow() {
        let inside = AtomicUsize::new(0);
        let (mut left, mut right) = (Vec::new(), Vec::new());
        let (l, r) = (&mut left, &mut right);
        let mut a = tailed(async { Some(1) }, |x: i32| {
            l.push(x);
            rendezvous(&inside, 2)
        });
        let mut b = tailed(async { Some(2) }, |x: i32| {
            r.push(x);
            rendezvous(&inside, 2)
        });
        block_on(join_tailed(&mut [&mut a, &mut b]));
        assert_eq!(
            (a.take(), b.take()),
            (Some(true), Some(true)),
            "the tails ran one at a time"
        );
        assert_eq!((left, right), (vec![1], vec![2]));
    }

    #[test]
    fn an_early_tail_runs_while_a_later_head_waits() {
        let early_tail_ran = AtomicBool::new(false);
        let mut a = tailed(async { Some(()) }, |()| {
            early_tail_ran.store(true, Ordering::Release)
        });
        let mut b = tailed(async { Some(until(&early_tail_ran).await) }, |seen| seen);
        block_on(join_tailed(&mut [&mut a, &mut b]));
        assert_eq!(a.take(), Some(()));
        assert_eq!(
            b.take(),
            Some(Ok(())),
            "the early tail waited for the late head"
        );
    }

    #[test]
    fn a_head_that_exits_skips_its_tail() {
        let ran = AtomicBool::new(false);
        let mut a = tailed(async { None::<()> }, |()| {
            ran.store(true, Ordering::Release)
        });
        let mut b = tailed(async { Some(3) }, |x: i32| x + 1);
        block_on(join_tailed(&mut [&mut a, &mut b]));
        assert_eq!((a.take(), b.take()), (None, Some(4)));
        assert!(!ran.load(Ordering::Acquire));
    }

    #[test]
    fn a_head_may_hold_what_is_not_send() {
        let shared = alloc::rc::Rc::new(core::cell::Cell::new(5));
        let mut a = tailed(
            async {
                let s = shared.clone();
                core::future::ready(()).await;
                Some(s.get())
            },
            |x: i32| x * 2,
        );
        block_on(join_tailed(&mut [&mut a]));
        assert_eq!(a.take(), Some(10));
    }

    /// CPU work that the optimizer cannot remove: about `ms` milliseconds of hashing.
    fn spin(ms: u64) -> u64 {
        let start = Instant::now();
        let mut h = 0u64;
        while start.elapsed() < Duration::from_millis(ms) {
            for i in 0..1000u64 {
                h = h.wrapping_mul(6364136223846793005).wrapping_add(i);
            }
        }
        h
    }

    /// `cargo test --features std --lib tails::tests::measure -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure() {
        for n in [2usize, 4, 8] {
            let start = Instant::now();
            let mut one_task = 0;
            for _ in 0..n {
                one_task ^= spin(20);
            }
            let sequential = start.elapsed();
            let mut branches: Vec<_> = (0..n)
                .map(|_| tailed(async { Some(()) }, |()| spin(20)))
                .collect();
            let start = Instant::now();
            let mut refs: Vec<&mut dyn TailBranch> = branches
                .iter_mut()
                .map(|b| b as &mut dyn TailBranch)
                .collect();
            block_on(join_tailed(&mut refs));
            let tailed_time = start.elapsed();
            std::println!(
                "{n} tails of 20 ms: one task {sequential:?}, join_tailed {tailed_time:?} ({one_task})"
            );
        }
    }
}
