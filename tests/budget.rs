//! The process-wide in-flight budget (`psync::set_in_flight_budget`). In its own test binary:
//! the budget is global, and the other tests measure peaks with it unlimited.

// The helpers (io, sum_row) are timers standing in for reads. psync no longer takes a
// name without a verb as a read, so each function declares them: `effects(read(..))`.
use psync::{Executor, graph, in_flight_beyond_first, set_in_flight_budget};
use std::{
    cell::{Cell, RefCell},
    future::{Future, poll_fn},
    pin::pin,
    rc::Rc,
    task::Poll,
};

thread_local! {
    static ACTIVE: Cell<usize> = const { Cell::new(0) };
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

/// Pending for `ticks` polls, then returns `value`. Tracks how many are in flight.
async fn io<T>(ticks: u32, value: T) -> T {
    let mut left = ticks;
    let mut started = false;
    let mut value = Some(value);
    poll_fn(move |cx| {
        if !started {
            started = true;
            ACTIVE.set(ACTIVE.get() + 1);
            PEAK.set(PEAK.get().max(ACTIVE.get()));
        }
        if left == 0 {
            ACTIVE.set(ACTIVE.get() - 1);
            return Poll::Ready(value.take().expect("polled after completion"));
        }
        left -= 1;
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await
}

/// Run on psync's executor for at most `max_polls` polls; the output if it finished, and the
/// peak of I/O in flight.
fn run<T: 'static>(
    future: impl Future<Output = T> + 'static,
    max_polls: usize,
) -> (Option<T>, usize) {
    PEAK.set(0);
    ACTIVE.set(0);
    let executor = Executor::default();
    let out = Rc::new(RefCell::new(None));
    let o = out.clone();
    executor.spawn(1, async move {
        let mut future = pin!(future);
        let mut polls = 0;
        let value = poll_fn(|cx| {
            polls += 1;
            if polls > max_polls {
                // Stop here: the future is dropped mid-flight, as a timeout would.
                return Poll::Ready(None);
            }
            future.as_mut().poll(cx).map(Some)
        })
        .await;
        *o.borrow_mut() = value;
    });
    executor.run_until_stalled();
    let value = out.borrow_mut().take();
    (value, PEAK.get())
}

const T: u32 = 10;

#[graph(effects(read(io, sum_row)))]
async fn nested() -> u64 {
    let mut total = 0;
    for i in 0..4u64 {
        let row = sum_row(i).await;
        total += row;
    }
    total
}

#[graph(effects(read(io, sum_row)))]
async fn sum_row(i: u64) -> u64 {
    let mut sub = 0;
    for j in 0..4u64 {
        let v = io(T, i * 10 + j).await;
        sub += v;
    }
    sub
}

// Four items each of 1 + 2 + 3 (the first is 0), counted once and then ten times.
const EXPECTED: u64 = 4 * (1 + 2 + 3) + 10 * 4 * (1 + 2 + 3);

// One test, because the budget is process-wide and tests run in parallel.
#[test]
fn the_budget_caps_nested_loops_and_never_deadlocks() {
    // Unlimited: the two loops multiply, 4 × 4 requests at once.
    let (out, peak) = run(nested(), usize::MAX);
    assert_eq!((out, peak), (Some(EXPECTED), 16));
    assert_eq!(in_flight_beyond_first(), 0);

    // Budget 0: every loop runs one item at a time, and still finishes.
    set_in_flight_budget(0);
    let (out, peak) = run(nested(), usize::MAX);
    assert_eq!((out, peak), (Some(EXPECTED), 1));
    assert_eq!(in_flight_beyond_first(), 0);

    // Budget 3: the outer loop's first row and each running inner loop's first request are
    // free; everything else shares three tokens. Rows in flight r = 1 + t_outer, requests in
    // flight = r + t_inner, with t_outer + t_inner <= 3: at most 4.
    set_in_flight_budget(3);
    let (out, peak) = run(nested(), usize::MAX);
    assert_eq!(out, Some(EXPECTED));
    assert!((2..=4).contains(&peak), "peak {peak}");
    assert_eq!(in_flight_beyond_first(), 0);

    // Cancelled mid-flight (dropped after 5 polls): every token comes back.
    let (out, _) = run(nested(), 5);
    assert_eq!(out, None);
    assert_eq!(in_flight_beyond_first(), 0);

    set_in_flight_budget(usize::MAX);
}
