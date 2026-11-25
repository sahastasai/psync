//! Traces for `psync-predict`, from functions annotated `#[psync::graph(profile)]`.
//!
//! Such a function runs as written, and reports every statement that awaits: its source line and
//! how long it took, by the clock you install. Install a clock and a sink once, before the run:
//!
//! ```ignore
//! fn clock() -> u64 { /* microseconds since some start */ }
//! fn sink(line: usize, cost: u64) { println!("{line} {cost}") }
//! psync::profile::install(clock, sink);
//! ```
//!
//! Without them, profiled statements report nothing. A statement left by `?`, `return` or
//! `break` reports nothing either, so trace a run that does not take an early exit.
use core::sync::atomic::{AtomicPtr, Ordering};

static CLOCK: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());
static SINK: AtomicPtr<()> = AtomicPtr::new(core::ptr::null_mut());

/// Use `clock` to time profiled statements and `sink` to receive each one's `(line, cost)`.
pub fn install(clock: fn() -> u64, sink: fn(usize, u64)) {
    CLOCK.store(clock as *mut (), Ordering::Release);
    SINK.store(sink as *mut (), Ordering::Release);
}

pub(crate) fn now() -> Option<u64> {
    let p = CLOCK.load(Ordering::Acquire);
    // SAFETY: only `install` stores here, and only a `fn() -> u64`.
    (!p.is_null()).then(|| unsafe { core::mem::transmute::<*mut (), fn() -> u64>(p) }())
}

pub(crate) fn record(line: usize, cost: u64) {
    let p = SINK.load(Ordering::Acquire);
    if !p.is_null() {
        // SAFETY: only `install` stores here, and only a `fn(usize, u64)`.
        let sink = unsafe { core::mem::transmute::<*mut (), fn(usize, u64)>(p) };
        sink(line, cost);
    }
}
