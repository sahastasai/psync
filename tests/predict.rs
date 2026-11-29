//! psync's what-if prediction (`psync_graph::predict`) against measurement: a sequential run's
//! trace of calls, with the schedule psync builds for the function, predicts the rewritten
//! function's time exactly. Time is counted in rounds: every poll of the function is one round,
//! and simulated I/O is ready a number of rounds after it starts, as a timer is, however often it
//! is polled in between. Both copies of each function have the same body.

// The helpers (tio) are timers standing in for reads. psync no longer takes a
// name without a verb as a read, so each function declares them: `effects(read(..))`.
use psync::{Executor, graph};
use psync_graph::predict::{Sample, predict};
use std::{
    cell::{Cell, RefCell},
    future::{Future, poll_fn},
    panic::Location,
    pin::pin,
    rc::Rc,
    task::Poll,
};

thread_local! {
    static TRACE: RefCell<Vec<Sample>> = const { RefCell::new(Vec::new()) };
    /// The current round.
    static NOW: Cell<u64> = const { Cell::new(0) };
    /// What `#[graph(effects(read(tio)), profile)]` functions report.
    static PROFILE: RefCell<Vec<Sample>> = const { RefCell::new(Vec::new()) };
}

/// Ready `ticks` rounds after it is first polled, then `value`. Records the line it was called
/// from and its cost.
#[track_caller]
fn tio<T>(ticks: u32, value: T) -> impl Future<Output = T> {
    let line = Location::caller().line() as usize;
    let mut value = Some(value);
    let mut deadline = None;
    poll_fn(move |cx| {
        let at = *deadline.get_or_insert_with(|| {
            TRACE.with_borrow_mut(|t| {
                t.push(Sample {
                    line,
                    cost: ticks.into(),
                })
            });
            NOW.get() + u64::from(ticks)
        });
        if NOW.get() >= at {
            return Poll::Ready(value.take().expect("polled after completion"));
        }
        cx.waker().wake_by_ref();
        Poll::Pending
    })
}

/// Run on psync's executor; returns the output, the time in polls, and the trace.
fn run<T: 'static>(future: impl Future<Output = T> + 'static) -> (T, u64, Vec<Sample>) {
    TRACE.with_borrow_mut(Vec::clear);
    NOW.set(0);
    let executor = Executor::default();
    let out = Rc::new(RefCell::new(None));
    let polls = Rc::new(Cell::new(0u64));
    let (o, p) = (out.clone(), polls.clone());
    executor.spawn(1, async move {
        let mut future = pin!(future);
        let value = poll_fn(|cx| {
            p.set(p.get() + 1);
            NOW.set(p.get() - 1);
            future.as_mut().poll(cx)
        })
        .await;
        *o.borrow_mut() = Some(value);
    });
    executor.run_until_stalled();
    let value = out.borrow_mut().take().expect("finished");
    // The last poll returns `Ready`; every other one waited.
    (value, polls.get() - 1, TRACE.with_borrow(Vec::clone))
}

/// The trace a `#[graph(effects(read(tio)), profile)]` copy reports, timed in rounds.
fn profiled<T: 'static>(future: impl Future<Output = T> + 'static) -> Vec<Sample> {
    psync::profile::install(
        || NOW.get(),
        |line, cost| PROFILE.with_borrow_mut(|p| p.push(Sample { line, cost })),
    );
    PROFILE.with_borrow_mut(Vec::clear);
    run(future);
    PROFILE.with_borrow(Vec::clone)
}

/// psync's report for the function `name` in this file, with real line numbers.
fn report_of(name: &str, bound: usize) -> psync_graph::Report {
    let file: syn::File = syn::parse_str(include_str!("predict.rs")).expect("parses");
    let mut f = file
        .items
        .into_iter()
        .find_map(|i| match i {
            syn::Item::Fn(f) if f.sig.ident == name => Some(f),
            _ => None,
        })
        .expect("function in this file");
    f.attrs.clear();
    let mut options = psync_graph::Options {
        bound,
        ..Default::default()
    };
    // As the annotated copies declare: `tio` reads.
    options.effects.reads.push("tio".into());
    psync_graph::transform_fn(&mut f, &options)
}

/// Predict from the sequential copy's trace, and measure the rewritten copy.
fn check<T: PartialEq + std::fmt::Debug + 'static>(
    name: &str,
    bound: usize,
    sequential: impl Future<Output = T> + 'static,
    rewritten: impl Future<Output = T> + 'static,
) -> (u64, u64) {
    let (a, seq_time, trace) = run(sequential);
    let (b, par_time, _) = run(rewritten);
    assert_eq!(a, b, "{name}: the rewrite changed the result");
    let p = predict(&report_of(name, bound), &trace);
    assert_eq!(
        p.sequential, seq_time,
        "{name}: the trace accounts for every poll"
    );
    assert_eq!(p.predicted, par_time, "{name}: prediction {p:?}");
    (seq_time, par_time)
}

const T: u32 = 10;

// Each function twice: `_seq` is compiled as written; the other is rewritten.

#[graph(off)]
async fn tree_seq() -> u32 {
    let a = tio(T, 1).await;
    let b = tio(2 * T, 2).await;
    let c = tio(T, a + b).await;
    let d = tio(3 * T, 4).await;
    c + d
}
#[graph(effects(read(tio)))]
async fn tree() -> u32 {
    let a = tio(T, 1).await;
    let b = tio(2 * T, 2).await;
    let c = tio(T, a + b).await;
    let d = tio(3 * T, 4).await;
    c + d
}

#[graph(off)]
async fn crossing_seq() -> (u32, u32) {
    let a1 = tio(T, 1).await;
    let a2 = tio(3 * T, 2).await;
    let b1 = tio(3 * T, a1 + 10).await;
    let b2 = tio(T, a1 + a2).await;
    (b1, b2)
}
#[graph(effects(read(tio)))]
async fn crossing() -> (u32, u32) {
    let a1 = tio(T, 1).await;
    let a2 = tio(3 * T, 2).await;
    let b1 = tio(3 * T, a1 + 10).await;
    let b2 = tio(T, a1 + a2).await;
    (b1, b2)
}

// Which path runs depends on the input: the trace has no sample for the branch not taken.
#[graph(off)]
async fn guarded_seq(slow: bool) -> u32 {
    let a = tio(T, 1).await;
    let b = if slow { tio(4 * T, 2).await } else { 0 };
    let c = tio(2 * T, 3).await;
    a + b + c
}
#[graph(effects(read(tio)))]
async fn guarded(slow: bool) -> u32 {
    let a = tio(T, 1).await;
    let b = if slow { tio(4 * T, 2).await } else { 0 };
    let c = tio(2 * T, 3).await;
    a + b + c
}

#[graph(off)]
async fn sizes_seq(costs: Vec<u32>) -> u32 {
    let mut total = 0;
    for c in costs {
        let size = tio(c, c).await;
        total += tio(1, size).await;
    }
    total
}
#[graph(effects(read(tio)), bound = 3)]
async fn sizes(costs: Vec<u32>) -> u32 {
    let mut total = 0;
    for c in costs {
        let size = tio(c, c).await;
        total += tio(1, size).await;
    }
    total
}

#[graph(effects(read(tio)))]
async fn sizes_unbounded(costs: Vec<u32>) -> u32 {
    let mut total = 0;
    for c in costs {
        let size = tio(c, c).await;
        total += tio(1, size).await;
    }
    total
}

// `#[graph(effects(read(tio)), profile)]` copies, which time their own statements.
#[graph(effects(read(tio)), profile)]
async fn tree_profiled() -> u32 {
    let a = tio(T, 1).await;
    let b = tio(2 * T, 2).await;
    let c = tio(T, a + b).await;
    let d = tio(3 * T, 4).await;
    c + d
}
#[graph(effects(read(tio)), profile)]
async fn guarded_profiled(slow: bool) -> u32 {
    let a = tio(T, 1).await;
    let b = if slow { tio(4 * T, 2).await } else { 0 };
    let c = tio(2 * T, 3).await;
    a + b + c
}
#[graph(effects(read(tio)), profile)]
async fn sizes_profiled(costs: Vec<u32>) -> u32 {
    let mut total = 0;
    for c in costs {
        let size = tio(c, c).await;
        total += tio(1, size).await;
    }
    total
}

/// Shift a trace's lines by `by` (from a copy of a function to another).
fn moved(trace: Vec<Sample>, by: isize) -> Vec<Sample> {
    trace
        .into_iter()
        .map(|s| Sample {
            line: s.line.wrapping_add_signed(by),
            cost: s.cost,
        })
        .collect()
}

#[test]
fn profile_reports_each_statement_once() {
    let off = |name| report_of(name, 16).regions[0].nodes[0].line as isize;
    // The profiled copies are the `_seq` copies, further down the file.
    let by = |a, b| off(a) - off(b);
    let (_, _, calls) = run(tree_seq());
    let trace = moved(profiled(tree_profiled()), by("tree_seq", "tree_profiled"));
    assert_eq!(trace, calls);
    for slow in [true, false] {
        let (_, measured, calls) = run(guarded_seq(slow));
        // The `if` is timed once, by its inner statement, on the same line.
        let trace = moved(
            profiled(guarded_profiled(slow)),
            by("guarded_seq", "guarded_profiled"),
        );
        assert_eq!(trace, calls);
        assert_eq!(trace.iter().map(|s| s.cost).sum::<u64>(), measured);
    }
    let costs = vec![30, 10, 10, 20, 10, 10];
    let (_, _, calls) = run(sizes_seq(costs.clone()));
    let by = report_of("sizes_seq", 3).loops[0].line as isize
        - report_of("sizes_profiled", 3).loops[0].line as isize;
    let trace = moved(profiled(sizes_profiled(costs.clone())), by);
    assert_eq!(trace, calls);
    // So the profiled trace predicts the rewritten loop's time just as well.
    let p = predict(&report_of("sizes_seq", 3), &trace);
    assert_eq!(p.predicted, run(sizes(costs)).1);
}

#[test]
fn levels_and_chains_are_predicted_exactly() {
    // a || b || d (3T), then c (T): c waits for a and b, and d for nothing.
    assert_eq!(
        check("tree_seq", 16, tree_seq(), tree()),
        (7 * T as u64, 4 * T as u64)
    );
    // a1 || a2 (3T), then b1 || b2 (3T).
    assert_eq!(
        check("crossing_seq", 16, crossing_seq(), crossing()),
        (8 * T as u64, 6 * T as u64)
    );
}

#[test]
fn each_path_is_predicted_from_its_own_trace() {
    let slow = check("guarded_seq", 16, guarded_seq(true), guarded(true));
    let fast = check("guarded_seq", 16, guarded_seq(false), guarded(false));
    assert_eq!(slow, (7 * T as u64, 4 * T as u64));
    assert_eq!(fast, (3 * T as u64, 2 * T as u64));
}

#[test]
fn prefetched_loops_are_predicted_with_their_bound() {
    // Both awaits are the prefix (the `+=` operand is hoisted): jobs of 31, 11, 11, 21, 11, 11
    // rounds, three at a time. The 21 starts at 11 and the last 11 at 22: all end by 33.
    let costs = vec![30, 10, 10, 20, 10, 10];
    assert_eq!(
        check(
            "sizes_seq",
            3,
            sizes_seq(costs.clone()),
            sizes(costs.clone())
        ),
        (96, 33)
    );
    // With all six at once, the longest sets the time.
    assert_eq!(
        check(
            "sizes_seq",
            16,
            sizes_seq(costs.clone()),
            sizes_unbounded(costs)
        ),
        (96, 31)
    );
}
