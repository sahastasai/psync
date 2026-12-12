//! `noted` invokes macros whose arguments are literals. Their expansions are hidden from the
//! tokens; the compiler's fact for each invocation says what they do. `note!` writes `log.txt`
//! (which `fetch_log` reads); `oops!` builds an error value, as datafusion's `internal_err!` does;
//! `fail!` returns, so its fact is opaque; `inner!` is defined in the function and may name its
//! locals, so it has no fact. `bump!`, `tick!` and `hit!` change a static without a call of
//! the user's: each is a write in its fact, or makes it opaque. `boom!` and `must!` may panic:
//! each fact says so.

use psync::graph;

pub fn append(msg: &str) {
    let _ = std::fs::write("log.txt", msg);
}

pub fn backtrace() -> String {
    String::new()
}

macro_rules! note {
    ($msg:literal) => {
        append($msg)
    };
}

macro_rules! oops {
    ($($arg:expr),*) => {
        format!("{}{}", format!($($arg),*), backtrace())
    };
}

macro_rules! fail {
    ($msg:literal) => {
        return Err($msg.to_string())
    };
}

static mut COUNTER: usize = 0;
static TICKS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
thread_local! {
    static HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

macro_rules! bump {
    () => {
        unsafe { COUNTER += 1 }
    };
}

macro_rules! tick {
    () => {
        TICKS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    };
}

macro_rules! hit {
    () => {
        HITS.with(|h| h.set(h.get() + 1))
    };
}

macro_rules! boom {
    ($msg:literal) => {
        panic!($msg)
    };
}

macro_rules! must {
    ($n:literal) => {
        $n.parse::<usize>().unwrap()
    };
}

async fn fetch_log() -> usize {
    std::fs::read_to_string("log.txt").map_or(0, |s| s.len())
}

async fn fetch_other() -> usize {
    1
}

#[graph]
pub async fn noted() -> Result<usize, String> {
    let a = fetch_other().await;
    note!("hello");
    let e = oops!("bad {a}");
    let b = fetch_log().await;
    if a > 10 {
        fail!("too many");
    }
    macro_rules! inner {
        () => {
            a + 1
        };
    }
    let c = inner!();
    bump!();
    tick!();
    hit!();
    let d = must!("7");
    if d > 7 {
        boom!("too big");
    }
    Ok(a + b + c + d + e.len())
}
