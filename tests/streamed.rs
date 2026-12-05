//! `#[psync::stream]`: a prefetched loop runs each item's rest as soon as that item's prefix (and
//! every earlier one) has finished, while later prefixes are still pending, so the rests' CPU work
//! overlaps the prefixes' I/O. The order is proved correct in `verify/Streamed.lean`
//! (`streamed_correct`).

// `fetch` is a timer standing in for a read; psync needs to be told so (`effects(read(..))`).
use psync::{Executor, graph};
use std::{
    cell::RefCell,
    future::{Future, poll_fn},
    pin::pin,
    rc::Rc,
    task::Poll,
};

thread_local! {
    /// What happened, in order: `p<i>` when item `i`'s prefix finished, `r<i>` when its rest ran.
    static LOG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn note(what: String) {
    LOG.with(|l| l.borrow_mut().push(what));
}

/// Pending for `ticks` polls, then logs `p<i>` and returns `i * 10`.
async fn fetch(i: usize, ticks: u32) -> usize {
    let mut left = ticks;
    poll_fn(move |cx| {
        if left == 0 {
            note(format!("p{i}"));
            return Poll::Ready(i * 10);
        }
        left -= 1;
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await
}

/// Run to completion on psync's executor; the output and the log.
fn run<T: 'static>(future: impl Future<Output = T> + 'static) -> (T, Vec<String>) {
    LOG.with(|l| l.borrow_mut().clear());
    let executor = Executor::default();
    let out = Rc::new(RefCell::new(None));
    let o = out.clone();
    executor.spawn(1, async move {
        let value = pin!(future).await;
        *o.borrow_mut() = Some(value);
    });
    executor.run_until_stalled();
    let value = out.borrow_mut().take().expect("finished");
    (value, LOG.with(|l| l.take()))
}

#[graph(effects(read(fetch)))]
async fn streamed(ticks: Vec<u32>) -> Vec<usize> {
    let mut out = Vec::new();
    #[psync::stream]
    for (i, t) in ticks.into_iter().enumerate() {
        let v = fetch(i, t).await;
        note(format!("r{i}"));
        out.push(v);
    }
    out
}

/// The same loop, prefixes first.
#[graph(effects(read(fetch)))]
async fn prefixes_first(ticks: Vec<u32>) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, t) in ticks.into_iter().enumerate() {
        let v = fetch(i, t).await;
        note(format!("r{i}"));
        out.push(v);
    }
    out
}

fn position(log: &[String], what: &str) -> usize {
    log.iter()
        .position(|w| w == what)
        .unwrap_or_else(|| panic!("{what} not in {log:?}"))
}

#[test]
fn an_early_rest_runs_while_later_prefixes_are_pending() {
    let (out, log) = run(streamed(vec![0, 20, 40]));
    assert_eq!(out, [0, 10, 20]);
    // Item 0's rest ran before item 1's prefix finished.
    assert!(position(&log, "r0") < position(&log, "p1"), "{log:?}");
    assert!(position(&log, "r1") < position(&log, "p2"), "{log:?}");
    // Each rest after its own prefix, and the rests in order.
    for i in 0..3 {
        assert!(
            position(&log, &format!("p{i}")) < position(&log, &format!("r{i}")),
            "{log:?}"
        );
    }
    assert!(position(&log, "r0") < position(&log, "r1"));
    assert!(position(&log, "r1") < position(&log, "r2"));
}

/// Red check: without `#[psync::stream]`, every prefix finishes before the first rest.
#[test]
fn without_the_hint_the_prefixes_come_first() {
    let (out, log) = run(prefixes_first(vec![0, 20, 40]));
    assert_eq!(out, [0, 10, 20]);
    assert_eq!(log, ["p0", "p1", "p2", "r0", "r1", "r2"]);
}

/// Prefixes finishing out of order: each rest still waits for its own prefix, and for the rests
/// before it.
#[test]
fn rests_keep_item_order_when_prefixes_finish_out_of_order() {
    let (out, log) = run(streamed(vec![30, 0, 10]));
    assert_eq!(out, [0, 10, 20]);
    assert!(position(&log, "p0") < position(&log, "r0"), "{log:?}");
    assert!(position(&log, "r0") < position(&log, "r1"), "{log:?}");
    assert!(position(&log, "r1") < position(&log, "r2"), "{log:?}");
}

#[graph(effects(read(fetch)))]
async fn stops_at(ticks: Vec<u32>, bad: usize) -> Result<Vec<usize>, usize> {
    let mut out = Vec::new();
    #[psync::stream]
    for (i, t) in ticks.into_iter().enumerate() {
        let v = fetch(i, t).await;
        note(format!("r{i}"));
        if i == bad {
            return Err(v);
        }
        out.push(v);
    }
    Ok(out)
}

/// A rest that ends the loop: the function returns what sequential code returns, and no later
/// rest runs. Later prefixes still running are dropped; they only read.
#[test]
fn a_rest_that_returns_ends_the_loop_as_written() {
    let (out, log) = run(stops_at(vec![0, 5, 400], 1));
    assert_eq!(out, Err(10));
    assert!(!log.iter().any(|w| w == "r2"), "{log:?}");
    assert!(
        !log.iter().any(|w| w == "p2"),
        "item 2's prefix should still be pending: {log:?}"
    );
}
