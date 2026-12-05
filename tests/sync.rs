//! Phase II: `#[psync::graph]` on synchronous functions. Statements marked `#[psync::par]` (or
//! recognized as blocking on the network or a process) run on threads beside independent ones,
//! with results, errors and panics as in sequential code.
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Blocks for `ms` milliseconds, then returns `value`, logging when it ran.
/// The tests measure wall-clock overlap, so they run one at a time: run side by side, they share
/// the worker pool and slow each other down.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn slow<T>(log: &Mutex<Vec<&'static str>>, name: &'static str, ms: u64, value: T) -> T {
    std::thread::sleep(Duration::from_millis(ms));
    log.lock().unwrap().push(name);
    value
}

// `log` records when each call ran: the test reads the schedule from it, so it is observed state.
// `slow` has no verb: `calls = read` takes it for a read, as the test means it.
#[psync::graph(observe(log), calls = read)]
fn three_downloads(log: &Mutex<Vec<&'static str>>) -> (u32, u32, u32) {
    #[psync::par]
    let a = slow(log, "a", 100, 1);
    #[psync::par]
    let b = slow(log, "b", 100, 2);
    #[psync::par]
    let c = slow(log, "c", 100, a + 10);
    (a, b, c)
}

#[test]
fn independent_blocking_statements_overlap() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let log = Mutex::new(Vec::new());
    let start = Instant::now();
    assert_eq!(three_downloads(&log), (1, 2, 11));
    let elapsed = start.elapsed();
    // `a` and `b` overlap, `c` waits for `a`: two steps, not three.
    assert!(elapsed < Duration::from_millis(280), "{elapsed:?}");
    assert!(elapsed >= Duration::from_millis(200), "{elapsed:?}");
    let log = log.into_inner().unwrap();
    let pos = |x| log.iter().position(|n| *n == x).unwrap();
    assert!(pos("a") < pos("c"), "{log:?}");
}

// `log` records when each call ran: the test reads the schedule from it, so it is observed state.
// `slow` has no verb: `calls = read` takes it for a read, as the test means it.
#[psync::graph(observe(log), calls = read)]
fn first_error_wins(log: &Mutex<Vec<&'static str>>) -> Result<u32, &'static str> {
    #[psync::par]
    let a: u32 = slow(log, "a", 100, Err("first"))?;
    #[psync::par]
    let b: u32 = slow(log, "b", 10, Err("second"))?;
    Ok(a + b)
}

#[test]
fn errors_are_replayed_in_program_order() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let log = Mutex::new(Vec::new());
    // `b` fails first in time, but sequential code would have stopped at `a`.
    assert_eq!(first_error_wins(&log), Err("first"));
}

// `log` records when each call ran: the test reads the schedule from it, so it is observed state.
// `slow` has no verb: `calls = read` takes it for a read, as the test means it.
#[psync::graph(observe(log), calls = read)]
fn panic_after_error(log: &Mutex<Vec<&'static str>>, fail: bool) -> Result<u32, &'static str> {
    #[psync::par]
    let a: u32 = slow(log, "a", 50, if fail { Err("early") } else { Ok(1) })?;
    #[psync::par]
    let b: u32 = slow(log, "b", 10, None::<u32>).expect("b is missing");
    Ok(a + b)
}

#[test]
fn an_earlier_error_wins_over_a_later_panic() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let log = Mutex::new(Vec::new());
    assert_eq!(panic_after_error(&log, true), Err("early"));
}

#[test]
fn a_panic_keeps_its_payload() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let log = Mutex::new(Vec::new());
    let r = std::panic::catch_unwind(|| panic_after_error(&log, false));
    let payload = r.unwrap_err();
    // `expect` panics with a `String`; the payload arrives as raised, not re-wrapped.
    let msg = payload
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert_eq!(msg, "b is missing");
}

#[psync::graph]
fn guard_keeps_its_place(m: &Mutex<u32>, log: &Mutex<Vec<&'static str>>) -> u32 {
    #[psync::par]
    let a = slow(log, "a", 30, 1);
    let mut g = m.lock().unwrap();
    *g += 1;
    #[psync::par]
    let b = slow(log, "b", 30, 2);
    drop(g);
    a + b
}

#[test]
fn a_held_lock_is_a_barrier() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (m, log) = (Mutex::new(0), Mutex::new(Vec::new()));
    assert_eq!(guard_keeps_its_place(&m, &log), 3);
    assert_eq!(*m.lock().unwrap(), 1);
}

/// A synchronous function returning a future: the async block inside is Phase I code.
#[psync::graph]
#[allow(clippy::manual_async_fn)]
fn returns_future(x: u32) -> impl std::future::Future<Output = u32> {
    async move {
        let a = async { x }.await;
        let b = async { x + 1 }.await;
        a + b
    }
}

#[test]
fn async_blocks_in_sync_functions_still_use_awaits() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut ex = psync::MultiExecutor::new(1);
    let _ = &mut ex;
    let v = std::thread::scope(|_| {
        let mut fut = std::pin::pin!(returns_future(2));
        let waker = std::task::Waker::noop();
        let mut cx = std::task::Context::from_waker(waker);
        loop {
            if let std::task::Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
                break v;
            }
        }
    });
    assert_eq!(v, 5);
}

#[psync::graph]
fn guarded_writes(
    dir: &str,
    log: &Mutex<Vec<&'static str>>,
    fail: bool,
) -> Result<(), &'static str> {
    #[psync::par]
    if !std::path::Path::new(&format!("{dir}/one")).exists() {
        let data: u32 = slow(log, "one", 100, if fail { Err("download") } else { Ok(1) })?;
        std::fs::write(format!("{dir}/one"), data.to_string()).map_err(|_| "write")?;
    }
    #[psync::par]
    if !std::path::Path::new(&format!("{dir}/two")).exists() {
        let data: u32 = slow(log, "two", 100, Ok(2))?;
        std::fs::write(format!("{dir}/two"), data.to_string()).map_err(|_| "write")?;
    }
    Ok(())
}

// `log` records when each call ran: the test reads the schedule from it, so it is observed state.
#[psync::graph(observe(log))]
fn speculative_writes(
    dir: &str,
    log: &Mutex<Vec<&'static str>>,
    fail: bool,
) -> Result<(), &'static str> {
    #[psync::par]
    if !std::path::Path::new(&format!("{dir}/one")).exists() {
        let data: u32 = slow(log, "one", 100, if fail { Err("download") } else { Ok(1) })?;
        std::fs::write(format!("{dir}/one"), data.to_string()).map_err(|_| "write")?;
    }
    #[psync::par]
    #[psync::speculate]
    if !std::path::Path::new(&format!("{dir}/two")).exists() {
        let data: u32 = slow(log, "two", 100, Ok(2))?;
        std::fs::write(format!("{dir}/two"), data.to_string()).map_err(|_| "write")?;
    }
    Ok(())
}

#[test]
fn a_failed_download_stops_later_writes() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("psync-sync-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.to_str().unwrap();
    let log = Mutex::new(Vec::new());
    assert_eq!(guarded_writes(d, &log, true), Err("download"));
    // Sequential code never reached the second `if`, so its file is not written.
    assert!(!dir.join("two").exists());
    assert_eq!(guarded_writes(d, &log, false), Ok(()));
    assert!(dir.join("one").exists() && dir.join("two").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn speculative_writes_overlap_and_keep_the_error() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("psync-spec-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.to_str().unwrap();
    let log = Mutex::new(Vec::new());
    // The second write may happen (that is what `speculate` allows), but the error is the first.
    assert_eq!(speculative_writes(d, &log, true), Err("download"));
    let _ = std::fs::remove_file(dir.join("two"));
    let start = Instant::now();
    assert_eq!(speculative_writes(d, &log, false), Ok(()));
    assert!(
        start.elapsed() < Duration::from_millis(170),
        "{:?}",
        start.elapsed()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A blocking file system for the gate tests: a read returns what the file held at the end of
/// 100 ms, a write lands at once and then takes 100 ms. Reading a file named `panic` panics.
mod fs {
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    /// Calls in flight now, and the most at once since [`reset`]: 2 means a read and a write
    /// overlapped, whatever the machine's load does to wall-clock time.
    #[psync::observed]
    static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
    #[psync::observed]
    static PEAK: AtomicUsize = AtomicUsize::new(0);

    /// Forget the peak.
    pub fn reset() {
        PEAK.store(0, Ordering::SeqCst);
    }

    /// The most calls in flight at once since [`reset`].
    pub fn peak() -> usize {
        PEAK.load(Ordering::SeqCst)
    }

    /// Whether `run` was seen overlapping its calls in one of five tries. Overlap is the speed
    /// property, and a loaded machine may start a worker thread too late once; ordering is the
    /// safety property, and is asserted on every run instead.
    pub fn overlaps_once(mut run: impl FnMut()) -> bool {
        (0..5).any(|_| {
            reset();
            run();
            peak() == 2
        })
    }

    /// Count the call as in flight while it sleeps 100 ms.
    fn busy() {
        let now = IN_FLIGHT.fetch_add(1, Ordering::SeqCst) + 1;
        PEAK.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    }

    pub fn read_to_string(p: &Path) -> std::io::Result<String> {
        busy();
        assert!(
            p.file_name().is_none_or(|n| n != "panic"),
            "read of `panic`"
        );
        std::fs::read_to_string(p)
    }

    pub fn write(p: &Path, s: &str) -> std::io::Result<()> {
        std::fs::write(p, s)?;
        busy();
        Ok(())
    }
}

#[psync::graph(speculate)]
fn read_then_write(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<String> {
    #[psync::par]
    let old = fs::read_to_string(src)?;
    #[psync::par]
    fs::write(dst, "new")?;
    Ok(old)
}

#[test]
fn computed_paths_are_compared_at_run_time_on_threads() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("sync-gates");
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a"), dir.join("b"));
    std::fs::write(&a, "old").unwrap();
    std::fs::write(&b, "old").unwrap();
    // Two files: the read and the write run side by side.
    assert!(fs::overlaps_once(|| {
        std::fs::write(&a, "old").unwrap();
        assert_eq!(read_then_write(&a, &b).unwrap(), "old");
    }));
    // One file, written two ways: the write waits for the read, which still sees the old text.
    std::fs::write(&a, "old").unwrap();
    fs::reset();
    assert_eq!(
        read_then_write(&a, &dir.join(".").join("a")).unwrap(),
        "old"
    );
    assert_eq!(fs::peak(), 1, "the write waits for the read");
    // The read panics while the write waits for it: the gate opens as the panic unwinds, and the
    // panic reaches the caller instead of the program hanging.
    let p = dir.join("panic");
    std::fs::write(&p, "old").unwrap();
    let caught = std::panic::catch_unwind(|| read_then_write(&p, &dir.join(".").join("panic")));
    assert!(caught.is_err());
}

#[psync::graph(speculate, path_text)]
fn read_then_write_text(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<String> {
    #[psync::par]
    let old = fs::read_to_string(src)?;
    #[psync::par]
    fs::write(dst, "new")?;
    Ok(old)
}

#[cfg(unix)]
#[test]
fn owned_files_compare_files_not_spellings() {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("owned-files");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b, link) = (dir.join("a"), dir.join("b"), dir.join("link"));
    std::fs::write(&a, "old").unwrap();
    std::fs::write(&b, "old").unwrap();
    std::os::unix::fs::symlink(&a, &link).unwrap();
    // With `path_text`, `link` and `a` differ: the write runs beside the read, which sees "new".
    assert_eq!(read_then_write_text(&link, &a).unwrap(), "new");
    // By identity (the default) they are one file: the write waits, and the read sees "old".
    std::fs::write(&a, "old").unwrap();
    assert_eq!(read_then_write(&link, &a).unwrap(), "old");
    // Two different files still run side by side.
    std::fs::write(&a, "old").unwrap();
    assert!(fs::overlaps_once(|| {
        std::fs::write(&a, "old").unwrap();
        assert_eq!(read_then_write(&a, &b).unwrap(), "old");
    }));
}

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
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
