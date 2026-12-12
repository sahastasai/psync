//! `MultiExecutor`: priorities across worker threads, live priority changes, bounded starvation
//! with fairness, and parallel speedup. Also, at the end, the CPU tails of async chains
//! (`#[psync::par]` after a chain's last await), which run on psync's thread pool.
use psync::{MultiExecutor, yield_now};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

/// Occupy the executor's only worker until `gate` is released, so tasks spawned meanwhile queue
/// up and their order is decided by the scheduler alone.
fn gated(executor: &MultiExecutor) -> Arc<Barrier> {
    let gate = Arc::new(Barrier::new(2));
    let g = gate.clone();
    executor.spawn(u16::MAX, async move {
        g.wait();
    });
    gate
}

#[test]
fn highest_priority_first_fifo_among_equals() {
    let executor = MultiExecutor::new(1);
    let gate = gated(&executor);
    let log = Arc::new(Mutex::new(Vec::new()));
    for (priority, id) in [(1, 0), (8, 1), (8, 2), (3, 3)] {
        let log = log.clone();
        executor.spawn(priority, async move {
            log.lock().unwrap().push(id);
        });
    }
    gate.wait();
    executor.wait_idle();
    assert_eq!(*log.lock().unwrap(), [1, 2, 3, 0]);
}

#[test]
fn priority_changes_move_queued_tasks() {
    let executor = MultiExecutor::new(1);
    let gate = gated(&executor);
    let log = Arc::new(Mutex::new(Vec::new()));
    let (a, b) = (log.clone(), log.clone());
    let low = executor.spawn(1, async move { a.lock().unwrap().push("low") });
    executor.spawn(2, async move { b.lock().unwrap().push("mid") });
    low.set_priority(5);
    gate.wait();
    executor.wait_idle();
    assert_eq!(*log.lock().unwrap(), ["low", "mid"]);
    assert!(low.is_finished());
}

/// A busy high-priority task that yields 200 times, and one low-priority task.
fn starve(executor: &MultiExecutor) -> usize {
    let gate = gated(executor);
    let log = Arc::new(Mutex::new(Vec::new()));
    let busy = log.clone();
    executor.spawn(10, async move {
        for i in 0..200 {
            busy.lock().unwrap().push(i);
            yield_now().await;
        }
    });
    let low = log.clone();
    executor.spawn(1, async move { low.lock().unwrap().push(usize::MAX) });
    gate.wait();
    executor.wait_idle();
    let log = log.lock().unwrap();
    log.iter().position(|v| *v == usize::MAX).expect("low ran")
}

#[test]
fn fairness_bounds_starvation() {
    // Strict priorities: the low task waits for all 200 steps.
    assert_eq!(starve(&MultiExecutor::new(1)), 200);
    // Every 4th pick takes the oldest ready task: the low task runs within a few steps.
    assert!(starve(&MultiExecutor::with_fairness(1, 4)) <= 4);
}

#[test]
fn workers_run_in_parallel() {
    fn spin(ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            std::hint::spin_loop();
        }
    }
    let executor = MultiExecutor::new(4);
    let start = Instant::now();
    for _ in 0..4 {
        executor.spawn(1, async { spin(100) });
    }
    executor.wait_idle();
    // Four 100 ms tasks on four workers: well under the 400 ms they take one after another.
    assert!(
        start.elapsed() < Duration::from_millis(300),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn block_on_returns_the_output() {
    let executor = MultiExecutor::new(2);
    let v = executor.block_on(3, async {
        yield_now().await;
        6 * 7
    });
    assert_eq!(v, 42);
}

// Phase II in async code: CPU work after a chain's last await, marked `#[psync::par]`, runs on a
// thread beside the other chains' tails that are ready in the same poll.
mod async_tails {
    use std::future::Future;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::{Context, Poll, Waker};
    use std::time::{Duration, Instant};

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            if let Poll::Ready(v) = future.as_mut().poll(&mut cx) {
                return v;
            }
        }
    }

    async fn fetch(x: i32) -> Result<i32, String> {
        psync::yield_now().await;
        if x < 0 { Err(format!("no {x}")) } else { Ok(x) }
    }

    /// True if `n` callers are inside at once within two seconds: only tails that run side by
    /// side can meet.
    fn meet(inside: &AtomicUsize, n: usize, value: i32) -> Option<i32> {
        inside.fetch_add(1, Ordering::AcqRel);
        let start = Instant::now();
        while inside.load(Ordering::Acquire) < n {
            if start.elapsed() > Duration::from_secs(2) {
                return None;
            }
            std::thread::yield_now();
        }
        Some(value)
    }

    fn count(ran: &AtomicUsize, value: i32) -> i32 {
        ran.fetch_add(1, Ordering::AcqRel);
        value
    }

    // `inside` and `ran` record how the tails ran: observed state, as `log` is above.
    #[psync::graph(observe(inside), calls = read)]
    async fn two_tails(inside: &AtomicUsize) -> Result<(Option<i32>, Option<i32>), String> {
        let a = fetch(1).await?;
        #[psync::par]
        let a2 = meet(inside, 2, a * 10);
        let b = fetch(2).await?;
        #[psync::par]
        let b2 = meet(inside, 2, b * 10);
        Ok((a2, b2))
    }

    #[test]
    fn tails_marked_par_run_side_by_side() {
        let inside = AtomicUsize::new(0);
        assert_eq!(block_on(two_tails(&inside)), Ok((Some(10), Some(20))));
    }

    #[psync::graph(observe(ran), calls = read)]
    async fn tails_with_exits(x: i32, y: i32, ran: &AtomicUsize) -> Result<(i32, i32), String> {
        let a = fetch(x).await?;
        #[psync::par]
        let a2 = count(ran, a * 2);
        let b = fetch(y).await?;
        #[psync::par]
        let b2 = b * 3;
        Ok((a2, b2))
    }

    #[test]
    fn an_exit_in_a_head_skips_its_tail_and_wins_in_order() {
        let ran = AtomicUsize::new(0);
        assert_eq!(block_on(tails_with_exits(1, 2, &ran)), Ok((2, 6)));
        assert_eq!(ran.load(Ordering::Acquire), 1);
        let ran = AtomicUsize::new(0);
        assert_eq!(
            block_on(tails_with_exits(-1, -2, &ran)),
            Err("no -1".into())
        );
        assert_eq!(
            ran.load(Ordering::Acquire),
            0,
            "a's tail ran after a's exit"
        );
        assert_eq!(block_on(tails_with_exits(3, -2, &ran)), Err("no -2".into()));
    }

    /// Pending for `ticks` polls (counting each in `polls`), then `x`.
    async fn slow(ticks: usize, x: i32, polls: &AtomicUsize) -> Result<i32, String> {
        for _ in 0..ticks {
            polls.fetch_add(1, Ordering::AcqRel);
            psync::yield_now().await;
        }
        Ok(x)
    }

    #[psync::graph(effects(read(fetch, slow)))]
    async fn cut_tail(x: i32, polls: &AtomicUsize) -> Result<(i32, i32), String> {
        let a = fetch(x).await?;
        #[psync::par]
        let a2 = a * 2;
        let b = slow(1000, 5, polls).await?;
        #[psync::par]
        let b2 = b * 3;
        Ok((a2, b2))
    }

    /// An exit cuts a later split chain whose head is pending, as it cuts a plain chain: its head
    /// is dropped (`b` only reads, so it may be cut).
    #[test]
    fn an_exit_cuts_a_later_split_chain() {
        let polls = AtomicUsize::new(0);
        assert_eq!(block_on(cut_tail(1, &polls)), Ok((2, 15)));
        assert_eq!(polls.load(Ordering::Acquire), 1000);
        let polls = AtomicUsize::new(0);
        assert_eq!(block_on(cut_tail(-1, &polls)), Err("no -1".into()));
        assert!(
            polls.load(Ordering::Acquire) < 10,
            "b's head ran on after a's exit: {} polls",
            polls.load(Ordering::Acquire)
        );
    }
}
