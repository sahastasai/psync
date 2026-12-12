//! Run-time overhead of the code `#[psync::graph]` generates for loops, on two hot paths:
//!
//! 1. `join_all_bounded`: `n` items, at most `bound` in flight, each waiting a pseudo-random
//!    number of ticks of a simulated reactor that wakes only the item whose I/O finished, as a
//!    real reactor does. Reports wall time and how many times items were polled.
//! 2. The prefetched loop's distinct-targets check: every item's target compared with every
//!    earlier one's, as `loops/items.rs` generates it, for URL, key and path targets.
//!
//! `cargo run --release --example rt_bench --features std` prints one JSON line per case.

use psync::__private::{ItemTarget, join_all_bounded};
use std::{
    cell::{Cell, RefCell},
    future::{Future, poll_fn},
    pin::pin,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
    time::Instant,
};

/// A reactor: wakers due at a tick. `advance` wakes only those due now.
#[derive(Default)]
struct Reactor {
    now: Cell<u64>,
    due: RefCell<std::collections::BTreeMap<u64, Vec<Waker>>>,
    polls: Cell<u64>,
}

impl Reactor {
    fn advance(&self) -> bool {
        let mut due = self.due.borrow_mut();
        let Some((&t, _)) = due.iter().next() else {
            return false;
        };
        self.now.set(t);
        for w in due.remove(&t).unwrap() {
            w.wake();
        }
        true
    }
}

/// Ready `ticks` after its first poll; registers its own waker once per wait.
fn io(r: &Rc<Reactor>, ticks: u64, value: u64) -> impl Future<Output = u64> + use<> {
    let r = r.clone();
    let mut at = None;
    poll_fn(move |cx| {
        r.polls.set(r.polls.get() + 1);
        let now = r.now.get();
        let when = *at.get_or_insert(now + ticks);
        if now >= when {
            return Poll::Ready(value);
        }
        // Register on the first poll only; a spurious re-poll does not re-register.
        if !registered(&r, when, cx) {
            r.due
                .borrow_mut()
                .entry(when)
                .or_default()
                .push(cx.waker().clone());
        }
        Poll::Pending
    })
}

thread_local! {
    static REGISTERED: RefCell<std::collections::HashSet<(u64, usize)>> = RefCell::default();
}

/// Whether this waker already waits for `when` (keeps the reactor's queue one entry per item).
fn registered(_r: &Reactor, when: u64, cx: &Context<'_>) -> bool {
    let key = (when, cx.waker().data() as usize);
    REGISTERED.with(|s| !s.borrow_mut().insert(key))
}

struct Flag(AtomicBool);
impl Wake for Flag {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Release);
    }
}

fn block_on<F: Future>(r: &Reactor, f: F) -> F::Output {
    let flag = Arc::new(Flag(AtomicBool::new(true)));
    let waker = Waker::from(flag.clone());
    let mut cx = Context::from_waker(&waker);
    let mut f = pin!(f);
    loop {
        if flag.0.swap(false, Ordering::AcqRel) {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
        } else if !r.advance() {
            panic!("deadlock: nothing due and nothing woken");
        }
    }
}

/// xorshift: the same pseudo-random wait per item on every run.
fn ticks(i: u64) -> u64 {
    let mut x = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    1 + x % 50
}

fn bench_join(n: u64, bound: usize) {
    REGISTERED.with(|s| s.borrow_mut().clear());
    let r = Rc::new(Reactor::default());
    let start = Instant::now();
    let out = block_on(
        &r,
        join_all_bounded((0..n).map(|i| io(&r, ticks(i), i)), bound),
    );
    let ms = start.elapsed().as_secs_f64() * 1e3;
    assert!(out.iter().copied().eq(0..n), "outputs in input order");
    println!(
        "{{\"case\":\"join_all_bounded\",\"n\":{n},\"bound\":{bound},\"ms\":{ms:.2},\"item_polls\":{},\"polls_per_item\":{:.2}}}",
        r.polls.get(),
        r.polls.get() as f64 / n as f64
    );
}

/// The generated check, verbatim in shape (psync-graph/src/loops/items.rs).
fn distinct(items: &[ItemTarget]) -> bool {
    let mut seen = Vec::<(&ItemTarget, bool)>::new();
    items.iter().all(|k| {
        let w = true;
        let ok = seen.iter().all(|(s, sw)| !((w || *sw) && k.overlaps(s)));
        seen.push((k, w));
        ok
    })
}

fn bench_targets(kind: &str, n: usize) {
    let items: Vec<ItemTarget> = (0..n)
        .map(|i| match kind {
            "url" => ItemTarget::Url(Some(format!("https://api.example.com/v1/items/{i}?full=1"))),
            "key" => ItemTarget::Key(Some(format!("cache:item:{i}"))),
            _ => ItemTarget::path(&format!("data/out/{i}.json")),
        })
        .collect();
    let start = Instant::now();
    let ok = distinct(&items);
    let ms = start.elapsed().as_secs_f64() * 1e3;
    assert!(ok, "every item's target is its own");
    println!(
        "{{\"case\":\"distinct_targets\",\"kind\":\"{kind}\",\"n\":{n},\"pairs\":{},\"ms\":{ms:.2}}}",
        n * (n - 1) / 2
    );
}

fn main() {
    for bound in [8, 64, 256] {
        bench_join(20_000, bound);
    }
    for kind in ["url", "key", "path"] {
        bench_targets(kind, 3_000);
    }
}
