//! Calls that reach a `thread_local!`, in synchronous code: on a pool thread they see another
//! copy. Last in the certificates' files, so the numbers of the others do not move.
use psync::graph;

use super::stash;

thread_local! {
    /// A per-thread cache, as `tracing` keeps its span.
    static CACHE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Reads this thread's cache, behind a helper.
fn cached() -> u32 {
    CACHE.with(|c| c.get())
}

/// The second job runs on a pool thread and reads its cache there: a different copy.
#[graph(calls = read)]
pub fn thread_cache() -> (u32, u32) {
    #[psync::par]
    let a = stash("e.json", "e").map_or(0, |_| 1);
    #[psync::par]
    let b = cached();
    (a, b)
}

/// The first job runs on the calling thread: its cache is the right one.
#[graph(calls = read)]
pub fn thread_cache_first() -> (u32, u32) {
    #[psync::par]
    let b = cached();
    #[psync::par]
    let a = stash("f.json", "f").map_or(0, |_| 1);
    (a, b)
}
