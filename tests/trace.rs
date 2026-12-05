//! The `trace` feature (P5, plan = run) on a task that moves between threads: it must report the
//! statements it cannot attribute, never compare a partial run, and never pass for the wrong
//! reason. And on a task that stays put, the same function is compared and equals its plan.
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

async fn step(x: u32) -> u32 {
    psync::yield_now().await;
    x
}

// Two independent awaits run as one join; `c` runs after it, in the task itself (a statement of
// its own, so that the task has one to run after it moves).
#[allow(clippy::let_and_return)]
#[psync::graph(effects(read(step)))]
async fn two() -> u32 {
    let a = step(1).await;
    let b = step(2).await;
    let c = a + b;
    c
}

/// The trace is global: one test at a time.
static ONE: Mutex<()> = Mutex::new(());

fn poll_once<F: Future + ?Sized>(f: Pin<&mut F>) -> Poll<F::Output> {
    f.poll(&mut Context::from_waker(Waker::noop()))
}

#[test]
fn a_task_that_stays_is_compared() {
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let before = psync::trace::summary();
    let mut task = Box::pin(two());
    let out = loop {
        if let Poll::Ready(v) = poll_once(task.as_mut()) {
            break v;
        }
    };
    let after = psync::trace::summary();
    assert_eq!(out, 3);
    assert_eq!(after.checked, before.checked + 1, "{after:?}");
    assert_eq!(after.untraceable, before.untraceable, "{after:?}");
}

#[test]
fn a_task_that_moves_reports_and_is_not_compared() {
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let before = psync::trace::summary();
    // Started here: the region begins and its join is created, then the task waits.
    let mut task: Pin<Box<dyn Future<Output = u32> + Send>> = Box::pin(two());
    assert!(poll_once(task.as_mut()).is_pending());
    // Finished on another thread.
    let out = std::thread::spawn(move || {
        loop {
            if let Poll::Ready(v) = poll_once(task.as_mut()) {
                break v;
            }
        }
    })
    .join()
    .unwrap();
    let after = psync::trace::summary();
    assert_eq!(out, 3);
    assert_eq!(
        after.checked, before.checked,
        "a partial run was compared: {after:?}"
    );
    assert!(
        after.untraceable > before.untraceable,
        "the move was not reported: {after:?}"
    );
}

/// Pending for `ticks` polls, then `x`.
async fn after(ticks: u32, x: u32) -> u32 {
    let mut left = ticks;
    std::future::poll_fn(move |cx| {
        if left == 0 {
            return Poll::Ready(x);
        }
        left -= 1;
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await
}

// A streamed loop, two items at a time: item 0's rest runs while item 1 is pending, and item 2
// starts after the loop's first turn. The trace must still attribute it to the loop's run.
#[psync::graph(bound = 2, effects(read(after)))]
async fn streamed_sum(ticks: Vec<u32>) -> u32 {
    let mut total = 0;
    #[psync::stream]
    for (i, t) in ticks.into_iter().enumerate() {
        let v = after(t, i as u32).await;
        total += v;
    }
    total
}

#[test]
fn a_streamed_loop_is_compared() {
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let before = psync::trace::summary();
    let mut task = Box::pin(streamed_sum(vec![0, 5, 10, 3]));
    let out = loop {
        if let Poll::Ready(v) = poll_once(task.as_mut()) {
            break v;
        }
    };
    let after = psync::trace::summary();
    assert_eq!(out, 6);
    assert_eq!(after.checked, before.checked + 1, "{after:?}");
    assert_eq!(after.untraceable, before.untraceable, "{after:?}");
}

// Each chain ends in CPU work marked `#[psync::par]`: its tail runs on psync's pool, beside the
// other chain's, and the run must still equal the plan.
#[psync::graph(effects(read(step)))]
async fn two_tails() -> (u32, u32) {
    let a = step(1).await;
    #[psync::par]
    let a2 = a * 10;
    let b = step(2).await;
    #[psync::par]
    let b2 = b * 10;
    (a2, b2)
}

#[test]
fn tails_on_threads_are_compared() {
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let before = psync::trace::summary();
    let mut task = Box::pin(two_tails());
    let out = loop {
        if let Poll::Ready(v) = poll_once(task.as_mut()) {
            break v;
        }
    };
    let after = psync::trace::summary();
    assert_eq!(out, (10, 20));
    assert_eq!(after.checked, before.checked + 1, "{after:?}");
    assert_eq!(after.untraceable, before.untraceable, "{after:?}");
}
