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

use crate::__private::{MaybeDone, Payload};
use alloc::vec::Vec;
use core::future::Future;
use core::task::{Context, Poll};

/// One branch of a join that may run a tail: a [`Tailed`] chain, or a plain [`MaybeDone`] one.
pub trait TailBranch {
    /// Poll the head if it has not finished. Returns true when the head finished during this
    /// call and its tail now waits to run.
    fn poll_head(&mut self, cx: &mut Context<'_>) -> bool;
    /// The tail, to run as a job of [`par_run`](crate::__private::par_run). Called once, after
    /// [`poll_head`](TailBranch::poll_head) returned true.
    fn tail(&mut self) -> &mut (dyn RunTail + Send);
    /// Whether the branch has finished: its head, and its tail if it has one.
    fn finished(&self) -> bool;
    /// The `trace` feature's key of the head's job, which its tail runs as (0: none).
    fn trace_key(&self) -> u64 {
        0
    }
    /// What the tail took on its recent runs, in nanoseconds (0: not known yet).
    fn estimate(&self) -> u64 {
        0
    }
}

/// What one split chain's tail costs, remembered across calls: a moving average of its run
/// times, in nanoseconds (0 until it has run). The generated code keeps one in a `static` per
/// chain.
pub struct TailCost(core::sync::atomic::AtomicU64);

impl TailCost {
    /// Not known yet.
    pub const fn new() -> Self {
        Self(core::sync::atomic::AtomicU64::new(0))
    }
    fn get(&self) -> u64 {
        self.0.load(core::sync::atomic::Ordering::Relaxed)
    }
    fn record(&self, ns: u64) {
        let ns = ns.max(1);
        let old = self.get();
        let new = if old == 0 { ns } else { (old * 3 + ns) / 4 };
        self.0.store(new, core::sync::atomic::Ordering::Relaxed);
    }
}

impl Default for TailCost {
    fn default() -> Self {
        Self::new()
    }
}

/// Handing a tail to a parked pool thread and waiting for it: about 10 µs (the Phase II design's
/// measurement).
const HANDOFF_NS: u64 = 10_000;
/// Tails go to threads only when what they save is worth `K` handoffs, as Phase II's adaptive
/// rule asks of a loop.
const K: u64 = 10;

/// A tail waiting to run: the part of a branch that crosses a thread.
pub trait RunTail {
    /// Run the tail on what its head handed it, keeping its result or its caught panic.
    fn run(&mut self);
}

enum Stage<X, F, R> {
    Waiting(F),
    Ready(X, F),
    Done(Result<R, Payload>),
    /// Cut by the join while the head was pending: neither the head nor the tail runs.
    Cut,
    Taken,
}

/// The part of a [`Tailed`] that crosses a thread: the tail, what its head handed it, and where
/// its run time is kept.
struct TailCell<X, F, R>(Stage<X, F, R>, &'static TailCost);

impl<X, F: FnOnce(X) -> R, R> RunTail for TailCell<X, F, R> {
    fn run(&mut self) {
        if let Stage::Ready(x, f) = core::mem::replace(&mut self.0, Stage::Taken) {
            let start = std::time::Instant::now();
            self.0 = Stage::Done(std::panic::catch_unwind(core::panic::AssertUnwindSafe(
                || f(x),
            )));
            self.1
                .record(u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX));
        }
    }
}

/// A chain split at its last await: the head, as the [`MaybeDone`] a plain chain would be, then
/// the synchronous tail, run on what the head returned. A panic in either is caught and kept,
/// as [`MaybeDone`] keeps one.
pub struct Tailed<H: Future + Unpin, F, R> {
    head: MaybeDone<H>,
    /// With the `trace` feature, the key of the head's job (0 without).
    key: u64,
    cell: TailCell<H::Output, F, R>,
}

/// A [`Tailed`] branch: `head` (from `maybe_done` or `maybe_done_at`), then `tail`, whose run
/// times are kept in `cost`.
pub fn tailed<H, F, R>(head: MaybeDone<H>, tail: F, cost: &'static TailCost) -> Tailed<H, F, R>
where
    H: Future + Unpin,
    F: FnOnce(H::Output) -> R,
{
    // `maybe_done_at` created the head's job just before this call, which takes it as argument.
    #[cfg(feature = "trace")]
    let key = crate::trace::last_created();
    #[cfg(not(feature = "trace"))]
    let key = 0;
    Tailed {
        head,
        key,
        cell: TailCell(Stage::Waiting(tail), cost),
    }
}

impl<H: Future + Unpin, F, R> Tailed<H, F, R> {
    /// The tail's result, or the panic of the head or the tail. Call after the join.
    pub fn take_caught(&mut self) -> Result<R, Payload> {
        match core::mem::replace(&mut self.cell.0, Stage::Taken) {
            Stage::Done(r) => r,
            _ => panic!("psync::graph: a tailed chain was taken before it finished"),
        }
    }

    /// Cut the branch, as [`MaybeDone::cut`]: if its head has not finished, drop it, and the
    /// tail never runs. A branch whose head has finished ran its tail in the same poll
    /// ([`poll_tailed`]), so there is nothing left to cut.
    pub fn cut(&mut self) {
        if let Stage::Waiting(_) = self.cell.0 {
            self.head.cut();
            self.cell.0 = Stage::Cut;
        }
    }

    /// [`Tailed::take_caught`], or `cut()`'s output for a branch that was cut, as
    /// [`MaybeDone::take_caught_or`].
    pub fn take_caught_or(&mut self, cut: impl FnOnce() -> R) -> Result<R, Payload> {
        if let Stage::Cut = self.cell.0 {
            self.cell.0 = Stage::Taken;
            return Ok(cut());
        }
        self.take_caught()
    }

    /// The tail's result, or the caught panic, once the branch has finished (and not been cut):
    /// the join reads from it whether the chain exited.
    pub fn result(&self) -> Option<&Result<R, Payload>> {
        match &self.cell.0 {
            Stage::Done(r) => Some(r),
            _ => None,
        }
    }
}

impl<H, F, R> TailBranch for Tailed<H, F, R>
where
    H: Future + Unpin,
    H::Output: Send,
    F: FnOnce(H::Output) -> R + Send,
    R: Send,
{
    fn poll_head(&mut self, cx: &mut Context<'_>) -> bool {
        if !matches!(self.cell.0, Stage::Waiting(_)) || !self.head.poll_step(cx) {
            return false;
        }
        let Stage::Waiting(f) = core::mem::replace(&mut self.cell.0, Stage::Taken) else {
            unreachable!()
        };
        match self.head.take_caught() {
            Ok(x) => {
                self.cell.0 = Stage::Ready(x, f);
                true
            }
            Err(p) => {
                self.cell.0 = Stage::Done(Err(p));
                false
            }
        }
    }

    fn tail(&mut self) -> &mut (dyn RunTail + Send) {
        // Only the cell crosses a thread; the head stays with the polling task.
        &mut self.cell
    }

    fn finished(&self) -> bool {
        matches!(self.cell.0, Stage::Done(_) | Stage::Cut | Stage::Taken)
    }

    fn trace_key(&self) -> u64 {
        self.key
    }

    fn estimate(&self) -> u64 {
        self.cell.1.get()
    }
}

impl<F: Future + Unpin> TailBranch for MaybeDone<F> {
    fn poll_head(&mut self, cx: &mut Context<'_>) -> bool {
        self.poll_step(cx);
        false
    }

    fn tail(&mut self) -> &mut (dyn RunTail + Send) {
        unreachable!("psync::graph: a chain without a tail has none to run")
    }

    fn finished(&self) -> bool {
        !matches!(self, MaybeDone::Pending(_))
    }
}

/// One poll of a join with tails: poll every unfinished head, then run the tails whose heads
/// finished in this poll, before returning. They run side by side, with
/// [`par_run`](crate::__private::par_run), unless their recent run times say a thread costs more
/// than it saves: then one after another on this thread. Returns true once every branch has
/// finished.
pub fn poll_tailed(branches: &mut [&mut dyn TailBranch], cx: &mut Context<'_>) -> bool {
    let mut ready = Vec::new();
    for (i, b) in branches.iter_mut().enumerate() {
        if b.poll_head(cx) {
            ready.push(i);
        }
    }
    if !ready.is_empty() {
        // Each tail runs as its head's job, so the trace sees it inside its own chain.
        let keys: Vec<u64> = ready.iter().map(|&i| branches[i].trace_key()).collect();
        let threads = worth_threads(
            &ready
                .iter()
                .map(|&i| branches[i].estimate())
                .collect::<Vec<_>>(),
        );
        let mut jobs: Vec<_> = branches
            .iter_mut()
            .enumerate()
            .filter(|(i, _)| ready.contains(i))
            .map(|(_, b)| {
                let cell = b.tail();
                move || cell.run()
            })
            .collect();
        let mut jobs: Vec<&mut (dyn FnMut() + Send)> = jobs
            .iter_mut()
            .map(|j| j as &mut (dyn FnMut() + Send))
            .collect();
        if threads {
            crate::par::par_run_keyed(&mut jobs, Some(&keys));
        } else {
            for (job, key) in jobs.iter_mut().zip(&keys) {
                crate::par::par_run_keyed(&mut [&mut **job], Some(&[*key]));
            }
        }
    }
    branches.iter().all(|b| b.finished())
}

/// Whether tails with these estimates (0: not known) are worth threads: side by side they save
/// all but the longest, and each one after the first costs a handoff. A tail not timed yet is
/// given the benefit of the doubt: the user marked it as worth a thread.
fn worth_threads(estimates: &[u64]) -> bool {
    if estimates.len() < 2 {
        return false;
    }
    if estimates.contains(&0) {
        return true;
    }
    let saved = estimates.iter().sum::<u64>() - estimates.iter().max().unwrap();
    saved > K * HANDOFF_NS * (estimates.len() as u64 - 1)
}

/// Poll every branch until all have finished, running each poll's ready tails together.
pub async fn join_tailed(branches: &mut [&mut dyn TailBranch]) {
    core::future::poll_fn(|cx| {
        if poll_tailed(branches, cx) {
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
    use crate::__private::maybe_done;

    fn cost() -> &'static TailCost {
        alloc::boxed::Box::leak(alloc::boxed::Box::new(TailCost::new()))
    }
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

    fn ok<R>(r: Result<R, Payload>) -> R {
        r.unwrap_or_else(|_| panic!("the branch panicked"))
    }

    #[test]
    fn tails_of_one_poll_run_side_by_side_and_borrow() {
        let inside = AtomicUsize::new(0);
        let (mut left, mut right) = (Vec::new(), Vec::new());
        let (l, r) = (&mut left, &mut right);
        let mut a = tailed(
            maybe_done(async { 1 }),
            |x: i32| {
                l.push(x);
                rendezvous(&inside, 2)
            },
            cost(),
        );
        let mut b = tailed(
            maybe_done(async { 2 }),
            |x: i32| {
                r.push(x);
                rendezvous(&inside, 2)
            },
            cost(),
        );
        block_on(join_tailed(&mut [&mut a, &mut b]));
        let met = (ok(a.take_caught()), ok(b.take_caught()));
        assert_eq!(met, (true, true), "the tails ran one at a time");
        assert_eq!((left, right), (vec![1], vec![2]));
    }

    #[test]
    fn an_early_tail_runs_while_a_later_head_waits() {
        let early_tail_ran = AtomicBool::new(false);
        let mut a = tailed(
            maybe_done(async {}),
            |()| early_tail_ran.store(true, Ordering::Release),
            cost(),
        );
        let mut b = tailed(
            maybe_done(async { until(&early_tail_ran).await }),
            |seen| seen,
            cost(),
        );
        block_on(join_tailed(&mut [&mut a, &mut b]));
        ok(a.take_caught());
        assert_eq!(
            ok(b.take_caught()),
            Ok(()),
            "the early tail waited for the late head"
        );
    }

    #[test]
    fn a_panicking_tail_is_kept_and_the_others_finish() {
        let other_ran = AtomicBool::new(false);
        let mut a = tailed(
            maybe_done(async { 1 }),
            |_: i32| -> i32 { panic!("tail") },
            cost(),
        );
        let mut b = tailed(
            maybe_done(async {}),
            |()| other_ran.store(true, Ordering::Release),
            cost(),
        );
        let mut plain = maybe_done(async { 7 });
        block_on(join_tailed(&mut [&mut a, &mut b, &mut plain]));
        let payload = a.take_caught().expect_err("the panic was kept");
        assert_eq!(payload.downcast_ref::<&str>(), Some(&"tail"));
        ok(b.take_caught());
        assert!(other_ran.load(Ordering::Acquire));
        assert_eq!(plain.take(), 7);
    }

    #[test]
    fn a_head_may_hold_what_is_not_send() {
        let shared = alloc::rc::Rc::new(core::cell::Cell::new(5));
        let mut a = tailed(
            maybe_done(async {
                let s = shared.clone();
                core::future::ready(()).await;
                s.get()
            }),
            |x: i32| x * 2,
            cost(),
        );
        block_on(join_tailed(&mut [&mut a]));
        assert_eq!(ok(a.take_caught()), 10);
    }

    #[test]
    fn threads_only_when_they_save_more_than_their_handoffs() {
        assert!(!worth_threads(&[]));
        assert!(!worth_threads(&[0]), "one tail runs here");
        assert!(worth_threads(&[0, 5]), "not timed yet: the mark decides");
        assert!(!worth_threads(&[2_000, 3_000]), "2 µs saved, 10 µs handoff");
        assert!(!worth_threads(&[90_000, 90_000]), "below ten handoffs");
        assert!(worth_threads(&[200_000, 300_000]));
        assert!(
            !worth_threads(&[50_000, 50_000, 50_000]),
            "100 µs saved, 200 µs asked"
        );
        assert!(worth_threads(&[300_000, 300_000, 300_000]));
    }

    #[test]
    fn cheap_tails_stay_on_the_polling_thread_once_timed() {
        let here = std::thread::current().id();
        let (a_cost, b_cost) = (cost(), cost());
        let run = || {
            let mut a = tailed(
                maybe_done(async {}),
                |()| std::thread::current().id(),
                a_cost,
            );
            let mut b = tailed(
                maybe_done(async {}),
                |()| std::thread::current().id(),
                b_cost,
            );
            block_on(join_tailed(&mut [&mut a, &mut b]));
            (ok(a.take_caught()), ok(b.take_caught()))
        };
        // First run: not timed yet, so side by side, the second on a pool thread.
        let (a, b) = run();
        assert_eq!(a, here);
        assert_ne!(b, here, "untimed tails go to threads");
        // Now both are known to take microseconds: one after the other, here.
        assert_eq!(run(), (here, here));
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
                .map(|_| tailed(maybe_done(async {}), |()| spin(20), cost()))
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
