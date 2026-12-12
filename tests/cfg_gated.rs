//! The macro's schedule keeps conditionally compiled work where `#[cfg]` put it. Found in loco's
//! `doctor::run_all`: an await inside a `#[cfg(feature = "with-db")]` call argument was hoisted
//! into an ungated `let`, which rustc rejected (E0658); had it compiled, the check would have run
//! with the feature off. `cfg(any())` is never set and `cfg(all())` always is, so one build covers
//! both sides of each gate. That this file compiles is half the test; the runs check that no gated
//! call ran when its gate is off.

// With a gate off, its function never reads `calls`, nor mutates what the gated code would. The
// trivial gates (`cfg(all())`) and the one-arm `match` are the shapes under test.
#![allow(
    unused_variables,
    unused_mut,
    clippy::non_minimal_cfg,
    clippy::match_single_binding
)]

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering};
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

async fn get(n: usize) -> usize {
    n
}

/// Counts its calls: a gated-off call that runs anyway shows up here.
async fn gated(calls: &AtomicUsize) -> usize {
    calls.fetch_add(1, Ordering::SeqCst);
    100
}

/// loco's shape: an await in a gated call argument.
#[psync::graph(effects(read(get, gated)))]
async fn argument(calls: &AtomicUsize) -> usize {
    let v = Vec::from(
        #[cfg(any())]
        [gated(calls).await],
        #[cfg(all())]
        [get(1).await],
    );
    let q = get(2).await;
    v[0] + q
}

/// A gated `match` on an await: hoisting its scrutinee would run the call with the gate off.
#[psync::graph(effects(read(get, gated)))]
async fn scrutinee(calls: &AtomicUsize) -> usize {
    let mut n = get(1).await;
    #[cfg(any())]
    match gated(calls).await {
        x => n += x,
    }
    let q = get(2).await;
    n + q
}

/// A gated `let` with no twin beside it: in a join branch it would be handed back unbound.
#[psync::graph(effects(read(get, gated)))]
async fn binding(calls: &AtomicUsize) -> usize {
    #[cfg(any())]
    let a = gated(calls).await;
    let q = get(2).await;
    let r = get(3).await;
    #[cfg(any())]
    let q = q + a;
    q + r
}

/// The same gates switched on: the gated work runs, once, in order.
#[psync::graph(effects(read(get, gated)))]
async fn switched_on(calls: &AtomicUsize) -> usize {
    #[cfg(all())]
    let a = gated(calls).await;
    let q = get(2).await;
    #[cfg(all())]
    let x = match gated(calls).await {
        x => x,
    };
    a + q + x
}

#[test]
fn gated_off_work_does_not_run() {
    let calls = AtomicUsize::new(0);
    assert_eq!(block_on(argument(&calls)), 3);
    assert_eq!(block_on(scrutinee(&calls)), 3);
    assert_eq!(block_on(binding(&calls)), 5);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn gated_on_work_runs_once() {
    let calls = AtomicUsize::new(0);
    assert_eq!(block_on(switched_on(&calls)), 202);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
