//! Phase II's thread-local hazard: a `#[psync::par]` statement that reads a `thread_local!` runs
//! on a pool thread and sees that thread's copy. Not a file the certificates cover: the schedule
//! here is the hazard, shown, not a certified one.
use std::time::Duration;

thread_local! {
    /// A per-thread cache, as `tracing` keeps its current span or a client its connection.
    static CACHE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

/// Blocks for `ms` milliseconds, then returns what this thread's cache holds, and whether it ran
/// on the thread `home`.
fn cached(ms: u64, home: std::thread::ThreadId) -> (Option<u32>, bool) {
    std::thread::sleep(Duration::from_millis(ms));
    (CACHE.with(|c| c.get()), std::thread::current().id() == home)
}

#[psync::graph(calls = read)]
fn two_cached_lookups(home: std::thread::ThreadId) -> ((Option<u32>, bool), (Option<u32>, bool)) {
    #[psync::par]
    let a = cached(30, home);
    #[psync::par]
    let b = cached(30, home);
    (a, b)
}

/// The hazard the planned *thread* effect closes (Phase II design, hazard 2): a call that reads a
/// `thread_local!` sees another thread's copy when `#[psync::par]` moves it to a pool thread. No
/// type says so, and without compiler facts the macro cannot see it. Sequential code returns the
/// calling thread's value twice; here the job on a pool thread sees an empty cache. When the
/// *thread* effect lands, both lookups stay on the calling thread and this test is turned around.
#[test]
fn a_thread_local_read_on_a_pool_thread_sees_another_copy() {
    CACHE.with(|c| c.set(Some(7)));
    let home = std::thread::current().id();
    let (a, b) = two_cached_lookups(home);
    // The first job runs on the calling thread and sees its cache.
    assert_eq!(a, (Some(7), true));
    // The second runs on a pool thread (the pool is idle, so it is not run inline), where the
    // cache was never filled: not what sequential code returns.
    assert_eq!(b, (None, false));
    CACHE.with(|c| c.set(None));
}
