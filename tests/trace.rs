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
