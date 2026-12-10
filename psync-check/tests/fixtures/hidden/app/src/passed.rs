//! A helper that writes the path it is given, called twice. With the compiler's facts, the macro
//! keys a run-time gate on each call's argument and compares the two files by identity: one file
//! under two names (a symlink, `a/../a/x`) runs in order, two files overlap
//! (`psync-check/tests/fixture.rs`, `passed_paths_are_gated_at_run_time`). This is what lets
//! `cargo psync check` take such a write as gated (`Effect::passed`).
//!
//! Not in `psync-cert`'s list of fixture files, so the certificates keep their numbers.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

/// How many `log` calls are running, and the most at once: measured, so `#[psync::observed]`.
#[psync::observed]
pub static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
#[psync::observed]
pub static PEAK: AtomicUsize = AtomicUsize::new(0);

/// Appends `line` to `p` by reading it, pausing, and writing it back: two overlapped calls on
/// one file lose one of the lines.
pub fn log(p: &Path, line: &str) -> std::io::Result<()> {
    let now = IN_FLIGHT.fetch_add(1, SeqCst) + 1;
    PEAK.fetch_max(now, SeqCst);
    let old = std::fs::read_to_string(p)?;
    std::thread::sleep(std::time::Duration::from_millis(300));
    let done = std::fs::write(p, old + line);
    IN_FLIGHT.fetch_sub(1, SeqCst);
    done
}

/// Safe: the gate orders the two calls when `a` and `b` are one file.
#[psync::graph(calls = read, explain)]
pub fn log_twice(a: &Path, b: &Path) -> std::io::Result<()> {
    #[psync::par]
    let r1 = log(a, "1");
    #[psync::par]
    let r2 = log(b, "2");
    r1.and(r2)
}
