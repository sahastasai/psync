//! Runtime support for `#[psync::graph]` expansions. Not a public API: the macro's
//! generated code is the only intended caller, and these items may change freely.

#[cfg(feature = "std")]
extern crate std;

use alloc::boxed::Box;
/// For generated code, which cannot name `alloc` itself.
pub use alloc::vec::Vec;
use core::{
    future::Future,
    pin::Pin,
    sync::atomic::{AtomicUsize, Ordering},
    task::{Context, Poll},
};

/// One branch of a concurrent join: a boxed future, its output, its panic, or nothing (taken).
///
/// A chain that panics is caught (wherever a panic can unwind: see `catch`), so the join runs every other chain of the level to
/// its end, and the generated code resumes the panic at the statement that raised it, in program
/// order among the exits: the first panic or exit sequential code would hit wins. Unwinding out
/// of the join instead would cancel the other chains halfway, including writes that come
/// *before* the panicking statement in the program and that sequential code had finished.
pub enum MaybeDone<F: Future + Unpin> {
    Pending(F),
    Done(F::Output),
    Panicked(Payload),
    Taken,
}

pub use catch::{Payload, resume};

/// Catching a chain's panic. It is on wherever a panic can unwind: with `std`, or on any target
/// with an operating system built with `panic = "unwind"` (std is there to link, whether or not
/// psync's `std` feature is on). Under `panic = "abort"` or on bare metal there is nothing to
/// catch: the process ends at the panic, with every chain.
#[cfg(any(feature = "std", all(panic = "unwind", not(target_os = "none"))))]
mod catch {
    extern crate std;
    use super::*;

    /// A caught panic.
    pub type Payload = Box<dyn core::any::Any + Send>;

    /// Resume a caught panic.
    pub fn resume(payload: Payload) -> ! {
        std::panic::resume_unwind(payload)
    }

    pub(super) fn poll<F: Future + Unpin>(
        future: &mut F,
        cx: &mut Context<'_>,
    ) -> Result<Poll<F::Output>, Payload> {
        std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| Pin::new(future).poll(cx)))
    }
}

/// See the other `catch`: here a panic cannot be caught, so there is none.
#[cfg(not(any(feature = "std", all(panic = "unwind", not(target_os = "none")))))]
mod catch {
    use super::*;

    /// A caught panic: there is none.
    pub type Payload = core::convert::Infallible;

    /// Resume a caught panic: there is none.
    pub fn resume(payload: Payload) -> ! {
        match payload {}
    }

    pub(super) fn poll<F: Future + Unpin>(
        future: &mut F,
        cx: &mut Context<'_>,
    ) -> Result<Poll<F::Output>, Payload> {
        Ok(Pin::new(future).poll(cx))
    }
}

/// Box a future so a join can poll it without unsafe pin projection.
pub fn maybe_done<F: Future>(future: F) -> MaybeDone<Pin<Box<F>>> {
    MaybeDone::Pending(Box::pin(future))
}

impl<F: Future + Unpin> MaybeDone<F> {
    /// Poll if still pending. Returns true once an output is available.
    /// A panic counts as done: it is kept for [`MaybeDone::take_caught`].
    pub fn poll_step(&mut self, cx: &mut Context<'_>) -> bool {
        if let MaybeDone::Pending(future) = self {
            match catch::poll(future, cx) {
                Ok(Poll::Ready(output)) => *self = MaybeDone::Done(output),
                Ok(Poll::Pending) => return false,
                // The future is dropped here, after its panic: it never runs again.
                Err(payload) => *self = MaybeDone::Panicked(payload),
            }
        }
        true
    }
    /// Take the output, resuming the chain's panic if it panicked. Panics unless `poll_step`
    /// returned true and nothing took it yet.
    pub fn take(&mut self) -> F::Output {
        match self.take_caught() {
            Ok(output) => output,
            Err(payload) => resume(payload),
        }
    }
    /// Take the output, or the chain's panic, for the generated code to resume in program order.
    pub fn take_caught(&mut self) -> Result<F::Output, Payload> {
        match core::mem::replace(self, MaybeDone::Taken) {
            MaybeDone::Done(output) => Ok(output),
            MaybeDone::Panicked(payload) => Err(payload),
            _ => panic!("psync::graph: output taken before completion"),
        }
    }
}

/// In a chain that waits, at run time, for the chain whose first statement is `ON` when their
/// file paths turn out to overlap (a gate), comparing `PAIRS` pairs of targets. It does nothing;
/// `cargo psync check` reads `ON`, and takes the pair as gated only if `PAIRS > 0`.
#[inline(always)]
pub fn gated_by<const ON: usize, const PAIRS: usize>() {}

/// Names the statement that follows it: statement `POS` (its index in its block) of region
/// `REGION` of the enclosing function. It names, and nothing else: `cargo psync check` recovers
/// which job runs the statement, in which join and in which order, from where this call is, and
/// compares that with the plan the macro embedded (`__PSYNC_PLAN_<REGION>`). It costs nothing,
/// unless the `trace` feature records the run (see `psync::trace`).
#[inline(always)]
pub fn stmt_at<const REGION: usize, const POS: usize>(_site: &'static Site) {
    #[cfg(feature = "trace")]
    crate::trace::stmt(_site, POS);
}

/// Names the statement whose recorded exit the code after it replays: statement `POS` of region
/// `REGION`. `cargo psync check` derives which jobs can exit from where these are (P5). It costs
/// nothing.
#[inline(always)]
pub fn exit_at<const REGION: usize, const POS: usize>() {}

/// Names the statement that follows it: statement `POS` of the prefix of prefetched loop `LOOP`
/// (`__PSYNC_LOOP_<LOOP>`, its plan, in `_site`). `cargo psync check` reads from where these are
/// which statements each item's prefix runs, and in which order (P5). It costs nothing, unless the
/// `trace` feature records the run.
#[inline(always)]
pub fn prefix_at<const LOOP: usize, const POS: usize>(_site: &'static Site) {
    #[cfg(feature = "trace")]
    crate::trace::loop_prefix(_site, POS);
}

/// The rest of prefetched loop `LOOP` starts here, for one item: its `REST` statements follow, in
/// order. `cargo psync check` reads that it runs after the prefixes' join and after the item's
/// recorded exits are replayed (P5). It costs nothing, unless the `trace` feature records the run.
#[inline(always)]
pub fn rest_at<const LOOP: usize, const REST: usize>(_site: &'static Site) {
    #[cfg(feature = "trace")]
    crate::trace::loop_rest(_site);
}

/// A prefetched loop (its plan in `_site`) starts here, before its items' prefixes are joined. It
/// costs nothing without the `trace` feature.
#[inline(always)]
pub fn loop_at(_site: &'static Site) {
    #[cfg(feature = "trace")]
    crate::trace::loop_begin(_site);
}

/// The next item's turn starts here, in the loop over the joined prefixes: its recorded exits are
/// replayed, then its rest runs. It costs nothing without the `trace` feature.
#[inline(always)]
pub fn item_at(_site: &'static Site) {
    #[cfg(feature = "trace")]
    crate::trace::loop_turn(_site);
}

/// The prefetched loop ran every item's turn: with the `trace` feature, its run is compared with
/// its plan here. A loop that ends otherwise (an exit, a `break`, a panic) is not compared.
#[inline(always)]
pub fn loop_end(_site: &'static Site) {
    #[cfg(feature = "trace")]
    crate::trace::loop_end(_site);
}

/// A region of a rewritten function: its embedded plan, and the function's file, line and name.
/// One `static` per region, so that the `trace` feature tells regions of different functions apart.
pub struct Site(
    pub &'static str,
    pub &'static str,
    pub u32,
    pub &'static str,
);

/// The region at `site` starts here. It costs nothing without the `trace` feature.
#[inline(always)]
pub fn region_at(_site: &'static Site) {
    #[cfg(feature = "trace")]
    crate::trace::begin(_site);
}

/// With the `trace` feature, a job's future runs as that job, so the statements it runs are
/// recorded as its own.
#[cfg(feature = "trace")]
pub struct Traced<F> {
    key: u64,
    future: F,
}

#[cfg(feature = "trace")]
impl<F: Future> Future for Traced<F> {
    type Output = F::Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        // SAFETY: `future` is structurally pinned: it is never moved out of `self`.
        let this = unsafe { self.get_unchecked_mut() };
        let key = this.key;
        let future = unsafe { Pin::new_unchecked(&mut this.future) };
        crate::trace::enter(key, || future.poll(cx))
    }
}

/// A synchronous chain's job, tagged for `cargo psync check` as [`maybe_done_at`] tags a future.
/// It returns the closure unchanged.
#[inline(always)]
pub fn job_at<
    const LEVEL: usize,
    const ORDER: usize,
    const LAST: usize,
    const EXITS: bool,
    const EXIT_AT: usize,
    const SPEC: bool,
    const INDEP: bool,
    F,
>(
    job: F,
) -> F {
    job
}

/// [`maybe_done`], tagged for `cargo psync check`: the chain belongs to level `LEVEL` of the
/// enclosing function, runs statements `ORDER` to `LAST` (of its region), may exit early (`EXITS`,
/// first at statement `EXIT_AT`), and carries the
/// `speculate` (`SPEC`) and `independent` (`INDEP`) hints. The tags cost nothing at run time.
#[inline(always)]
pub fn maybe_done_at<
    const LEVEL: usize,
    const ORDER: usize,
    const LAST: usize,
    const EXITS: bool,
    const EXIT_AT: usize,
    const SPEC: bool,
    const INDEP: bool,
    F: Future,
>(
    future: F,
) -> MaybeDone<Pin<Box<Job<F>>>> {
    #[cfg(feature = "trace")]
    let future = Traced {
        key: crate::trace::create(),
        future,
    };
    maybe_done(future)
}

/// A job's future as the join polls it: itself, or with the `trace` feature [`Traced`].
#[cfg(not(feature = "trace"))]
pub type Job<F> = F;
/// A job's future as the join polls it: itself, or with the `trace` feature [`Traced`].
#[cfg(feature = "trace")]
pub type Job<F> = Traced<F>;

/// The process-wide budget of extra loop items in flight (see [`crate::set_in_flight_budget`]).
static BUDGET: AtomicUsize = AtomicUsize::new(usize::MAX);
/// Extra loop items in flight now, across every prefetched loop of the process.
static EXTRA: AtomicUsize = AtomicUsize::new(0);

pub(crate) fn set_budget(limit: usize) {
    BUDGET.store(limit, Ordering::Relaxed);
}

pub(crate) fn extra_in_flight() -> usize {
    EXTRA.load(Ordering::Relaxed)
}

/// Take one token, if the budget has one left.
fn take_token() -> bool {
    EXTRA
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < BUDGET.load(Ordering::Relaxed)).then_some(n + 1)
        })
        .is_ok()
}

fn give_tokens(n: usize) {
    if n > 0 {
        EXTRA.fetch_sub(n, Ordering::AcqRel);
    }
}

/// Run the futures yielded by `iter`, at most `bound` at a time, returning outputs in input order.
///
/// Every item beyond the first one in flight also needs a token from the process-wide budget. The
/// first is free, so every loop always makes progress and nested loops cannot deadlock. A loop
/// refused a token tries again when one of its own items finishes (it always has one running).
///
/// An item that panics: the items already started run to their end, no new one starts, and the
/// panic is resumed (see [`join_all_bounded_caught`], which a prefetched loop uses instead).
pub async fn join_all_bounded<I>(iter: I, bound: usize) -> Vec<<I::Item as Future>::Output>
where
    I: Iterator,
    I::Item: Future,
{
    join_all_bounded_caught(iter, bound)
        .await
        .into_iter()
        .map(|r| r.unwrap_or_else(|payload| resume(payload)))
        .collect()
}

/// [`join_all_bounded`], keeping each item's panic. Once an item panics no new item starts (the
/// loop as written never reaches them), but the items already started run to their end: a
/// started write is never dropped. The output has one entry per started item, in input order; a
/// prefetched loop resumes the panic at that item's turn, after the earlier items' bodies, where
/// sequential code meets it.
pub fn join_all_bounded_caught<I>(iter: I, bound: usize) -> JoinAllBounded<I>
where
    I: Iterator,
    I::Item: Future,
{
    JoinAllBounded {
        iter: Some(Box::new(iter)),
        active: Vec::new(),
        results: Vec::new(),
        bound: bound.max(1),
        tokens: 0,
        #[cfg(feature = "trace")]
        keys: Vec::new(),
    }
}

pub struct JoinAllBounded<I: Iterator>
where
    I::Item: Future,
{
    // Boxed: the iterator is never pinned, so it need not be `Unpin`.
    iter: Option<Box<I>>,
    active: Vec<(usize, Pin<Box<I::Item>>)>,
    results: Vec<Option<Result<<I::Item as Future>::Output, Payload>>>,
    bound: usize,
    /// Budget tokens held: one per active item beyond the first.
    tokens: usize,
    /// With the `trace` feature, each started item's job key (0: not a loop's item).
    #[cfg(feature = "trace")]
    keys: Vec<u64>,
}

impl<I: Iterator> Drop for JoinAllBounded<I>
where
    I::Item: Future,
{
    // Dropped early (cancelled), it gives its tokens back.
    fn drop(&mut self) {
        give_tokens(self.tokens);
    }
}

// Futures are boxed and outputs are never pinned, so moving the combinator is fine.
impl<I: Iterator> Unpin for JoinAllBounded<I> where I::Item: Future {}

impl<I> Future for JoinAllBounded<I>
where
    I: Iterator,
    I::Item: Future,
{
    type Output = Vec<Result<<I::Item as Future>::Output, Payload>>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        loop {
            // Start new items up to the bound, so each starts as soon as a slot frees.
            while this.active.len() < this.bound && this.iter.is_some() {
                // Beyond the first item in flight, each needs a token from the budget.
                let token = !this.active.is_empty();
                if token && !take_token() {
                    break;
                }
                let Some(next) = this.iter.as_mut().and_then(Iterator::next) else {
                    this.iter = None;
                    if token {
                        give_tokens(1);
                    }
                    break;
                };
                this.tokens += token as usize;
                // With the `trace` feature, an item of a prefetched loop's join runs as its job.
                #[cfg(feature = "trace")]
                this.keys.push(crate::trace::loop_item(this.results.len()));
                this.active.push((this.results.len(), Box::pin(next)));
                this.results.push(None);
            }
            let before = this.active.len();
            let results = &mut this.results;
            let mut panicked = false;
            #[cfg(feature = "trace")]
            let keys = &this.keys;
            this.active.retain_mut(|(index, future)| {
                #[cfg(feature = "trace")]
                let polled = crate::trace::enter(keys[*index], || catch::poll(future, cx));
                #[cfg(not(feature = "trace"))]
                let polled = catch::poll(future, cx);
                match polled {
                    Ok(Poll::Ready(output)) => {
                        results[*index] = Some(Ok(output));
                        false
                    }
                    Ok(Poll::Pending) => true,
                    Err(payload) => {
                        results[*index] = Some(Err(payload));
                        panicked = true;
                        false
                    }
                }
            });
            // After a panic, start nothing new: the loop as written stops at that item.
            if panicked {
                this.iter = None;
            }
            // Keep one token per active item beyond the first.
            let keep = this.active.len().saturating_sub(1);
            if this.tokens > keep {
                give_tokens(this.tokens - keep);
                this.tokens = keep;
            }
            if this.active.is_empty() && this.iter.is_none() {
                let results = core::mem::take(&mut this.results);
                return Poll::Ready(results.into_iter().map(|r| r.expect("completed")).collect());
            }
            // Nothing finished, so nothing new can start: wait for a wake.
            if this.active.len() == before {
                return Poll::Pending;
            }
        }
    }
}

/// `?`-style split of a `Result` or `Option` into its value or a residual to rethrow later.
pub trait Branch {
    type Output;
    type Residual: Rethrow;
    fn branch(self) -> Result<Self::Output, Self::Residual>;
}

/// Re-raise a residual through the caller's own `?`, so `From` conversions match the original.
pub trait Rethrow {
    type Carrier;
    fn rethrow(self) -> Self::Carrier;
}

pub struct ResultResidual<E>(pub E);
pub struct OptionResidual;

impl<T, E> Branch for Result<T, E> {
    type Output = T;
    type Residual = ResultResidual<E>;
    fn branch(self) -> Result<T, ResultResidual<E>> {
        self.map_err(ResultResidual)
    }
}
impl<T> Branch for Option<T> {
    type Output = T;
    type Residual = OptionResidual;
    fn branch(self) -> Result<T, OptionResidual> {
        self.ok_or(OptionResidual)
    }
}
impl<E> Rethrow for ResultResidual<E> {
    type Carrier = Result<(), E>;
    fn rethrow(self) -> Result<(), E> {
        Err(self.0)
    }
}
impl Rethrow for OptionResidual {
    type Carrier = Option<()>;
    fn rethrow(self) -> Option<()> {
        None
    }
}

/// Returns `f` unchanged. Passing the async closure through this function gives its parameter
/// the item type of `iter` (a closure defined on its own cannot have it inferred from later use).
pub fn over<I, F, T>(_iter: &I, f: F) -> F
where
    I: IntoIterator,
    F: AsyncFn(I::Item) -> T,
{
    f
}

/// [`over`], tagged for `cargo psync check`: the prefetched prefix of loop `LOOP`, in a body that
/// may end the loop early (`TERMINATES`), with the `speculate` and `independent` hints.
#[inline(always)]
pub fn over_at<
    const LOOP: usize,
    const TERMINATES: bool,
    const SPEC: bool,
    const INDEP: bool,
    I,
    F,
    T,
>(
    iter: &I,
    f: F,
) -> F
where
    I: IntoIterator,
    F: AsyncFn(I::Item) -> T,
{
    over(iter, f)
}

/// For `#[psync::graph(yield_every = N)]`: true on every `N`-th call from one loop (`ticks` is a
/// counter static to that loop), when the loop should yield to the executor.
#[inline(always)]
pub fn tick(ticks: &core::sync::atomic::AtomicU32, every: u32) -> bool {
    ticks.fetch_add(1, core::sync::atomic::Ordering::Relaxed) % every == every - 1
}

pub use crate::future::yield_now;

/// For `#[psync::graph(profile)]`: the clock before a statement.
#[inline]
pub fn profile_start() -> Option<u64> {
    crate::profile::now()
}

/// For `#[psync::graph(profile)]`: report the statement on `line` that started at `start`.
#[inline]
pub fn profile_end(start: Option<u64>, line: u32) {
    if let (Some(s), Some(e)) = (start, crate::profile::now()) {
        crate::profile::record(line as usize, e.saturating_sub(s));
    }
}
#[cfg(feature = "std")]
pub use crate::files::{FileId, files_overlap, paths_overlap};
#[cfg(feature = "std")]
pub use crate::par::par_run;

/// [`Gate`] for synchronous code: a job on a thread blocks until the earlier job it waits for has
/// ended. Opened by the guard [`SyncGate::opener`] returns, so it opens even when the earlier job
/// panics (its panic is caught and replayed later, and the waiting job must not block forever).
///
/// It cannot deadlock in [`par_run`]: a job only waits for a job before it in the level, the first
/// job runs on the calling thread, every other job gets a worker of its own, and jobs past the
/// pool's limit run on the calling thread in order, after every job before them.
#[cfg(feature = "std")]
pub struct SyncGate {
    open: std::sync::Mutex<bool>,
    done: std::sync::Condvar,
}

#[cfg(feature = "std")]
impl Default for SyncGate {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "std")]
impl SyncGate {
    pub const fn new() -> Self {
        Self {
            open: std::sync::Mutex::new(false),
            done: std::sync::Condvar::new(),
        }
    }

    /// Opens the gate when dropped: at the end of the job, or as its panic unwinds.
    pub fn opener(&self) -> SyncGateOpener<'_> {
        SyncGateOpener(self)
    }

    /// Block until the gate opens.
    pub fn wait(&self) {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        while !*open {
            open = self.done.wait(open).unwrap_or_else(|e| e.into_inner());
        }
    }
}

#[cfg(feature = "std")]
pub struct SyncGateOpener<'a>(&'a SyncGate);

#[cfg(feature = "std")]
impl Drop for SyncGateOpener<'_> {
    fn drop(&mut self) {
        *self.0.open.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.0.done.notify_all();
    }
}

/// Orders two chains of one join at run time: the later one waits for the earlier one's end when
/// the files they touch turn out to overlap (the macro could not tell them apart from tokens).
/// All chains of a join are polled by one task, so one waker slot suffices; the lock is never
/// contended, and the gate is `Sync` so the function's future stays `Send`.
pub struct Gate {
    open: core::sync::atomic::AtomicBool,
    lock: core::sync::atomic::AtomicBool,
    waker: core::cell::UnsafeCell<Option<core::task::Waker>>,
}

// SAFETY: `waker` is only touched while `lock` is held.
unsafe impl Sync for Gate {}

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

impl Gate {
    pub const fn new() -> Self {
        Self {
            open: core::sync::atomic::AtomicBool::new(false),
            lock: core::sync::atomic::AtomicBool::new(false),
            waker: core::cell::UnsafeCell::new(None),
        }
    }

    fn with_waker<R>(&self, f: impl FnOnce(&mut Option<core::task::Waker>) -> R) -> R {
        use core::sync::atomic::Ordering;
        while self
            .lock
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            core::hint::spin_loop();
        }
        // SAFETY: the lock is held.
        let r = f(unsafe { &mut *self.waker.get() });
        self.lock.store(false, Ordering::Release);
        r
    }

    /// Opens the gate when dropped: at the end of the chain, or as its panic unwinds (the panic
    /// is caught and the join goes on, so the waiting chain must not wait forever).
    pub fn opener(&self) -> GateOpener<'_> {
        GateOpener(self)
    }

    /// The earlier chain has ended.
    pub fn open(&self) {
        self.open.store(true, core::sync::atomic::Ordering::Release);
        if let Some(w) = self.with_waker(Option::take) {
            w.wake();
        }
    }

    /// Wait until [`Gate::open`].
    pub async fn wait(&self) {
        core::future::poll_fn(|cx| {
            if self.open.load(core::sync::atomic::Ordering::Acquire) {
                return Poll::Ready(());
            }
            self.with_waker(|w| *w = Some(cx.waker().clone()));
            // Opened between the check and the store: do not miss it.
            if self.open.load(core::sync::atomic::Ordering::Acquire) {
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
        .await
    }
}

/// See [`Gate::opener`].
pub struct GateOpener<'a>(&'a Gate);

impl Drop for GateOpener<'_> {
    fn drop(&mut self) {
        self.0.open();
    }
}

/// A gate's view of an HTTP URL or Redis key: its text, when its type has `Display`.
///
/// `(&Key(&x)).text()` finds [`KeyText`] when `x: Display` and the fallback [`NoKeyText`]
/// otherwise (method lookup tries `&Key` before `&&Key`), so the generated code compiles for any
/// type, and a key without text counts as overlapping everything.
pub struct Key<'a, T: ?Sized>(pub &'a T);

pub trait KeyText {
    fn text(&self) -> Option<alloc::string::String>;
}

impl<T: core::fmt::Display + ?Sized> KeyText for Key<'_, T> {
    fn text(&self) -> Option<alloc::string::String> {
        use alloc::string::ToString;
        Some(self.0.to_string())
    }
}

pub trait NoKeyText {
    fn text(&self) -> Option<alloc::string::String>;
}

impl<T: ?Sized> NoKeyText for &Key<'_, T> {
    fn text(&self) -> Option<alloc::string::String> {
        None
    }
}

/// Whether two URLs may name the same resource: their paths (after the scheme and host, without
/// query or fragment) are equal or one contains the other, segment by segment, as files are
/// compared. A URL without text overlaps everything.
pub fn urls_overlap(a: Option<alloc::string::String>, b: Option<alloc::string::String>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return true;
    };
    fn path(url: &str) -> &str {
        let url = url.split(['?', '#']).next().unwrap_or("");
        let url = match url.find("://") {
            Some(i) => {
                let rest = &url[i + 3..];
                rest.find('/').map_or("", |j| &rest[j..])
            }
            None => url,
        };
        url.trim_end_matches('/')
    }
    let (a, b) = (path(&a), path(&b));
    let within = |long: &str, short: &str| {
        long.strip_prefix(short)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    within(a, b) || within(b, a)
}

/// Whether two Redis keys are one key. A key without text overlaps everything.
pub fn keys_overlap(a: Option<alloc::string::String>, b: Option<alloc::string::String>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

/// A target of one item of a prefetched loop, for the check that items touch different ones.
#[cfg(feature = "std")]
pub enum ItemTarget {
    /// A file path, normalized as [`Gate`]'s are.
    Path(std::path::PathBuf),
    /// A file by identity (`owned_files`): inode and resolved path.
    File(FileId),
    /// An HTTP URL's text, if it has one.
    Url(Option<alloc::string::String>),
    /// A Redis key's text, if it has one.
    Key(Option<alloc::string::String>),
}

#[cfg(feature = "std")]
impl ItemTarget {
    pub fn path(p: &dyn AsRef<std::path::Path>) -> Self {
        ItemTarget::Path(
            p.as_ref()
                .components()
                .filter(|c| !matches!(c, std::path::Component::CurDir))
                .collect(),
        )
    }

    /// A file by identity, resolved now (`owned_files`).
    pub fn file(p: &dyn AsRef<std::path::Path>) -> Self {
        ItemTarget::File(FileId::of(p))
    }

    /// Whether two targets may be one. A path contains the paths under it; a URL, those under
    /// its path. A file and a service never alias; a URL and a key are compared conservatively.
    pub fn overlaps(&self, other: &Self) -> bool {
        use ItemTarget::*;
        match (self, other) {
            (Path(a), Path(b)) => a.starts_with(b) || b.starts_with(a),
            (File(a), File(b)) => a.overlaps(b),
            (Path(_) | File(_), Path(_) | File(_)) => true,
            (Url(a), Url(b)) => urls_overlap(a.clone(), b.clone()),
            (Key(a), Key(b)) => keys_overlap(a.clone(), b.clone()),
            (Path(_) | File(_), _) | (_, Path(_) | File(_)) => false,
            _ => true,
        }
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use alloc::string::ToString;

    #[test]
    fn urls_overlap_by_path_segments() {
        let o = |a: &str, b: &str| urls_overlap(Some(a.to_string()), Some(b.to_string()));
        assert!(o("https://h/users/1", "/users/1/"));
        assert!(o("https://h/users", "https://other/users/1?x=2"));
        assert!(o("https://h", "https://h/anything"));
        assert!(!o("https://h/users/1", "https://h/users/10"));
        assert!(!o("/users/1", "/posts/1"));
        assert!(urls_overlap(None, Some("/a".to_string())));
    }

    #[cfg(feature = "std")]
    #[test]
    fn item_targets_overlap_by_kind() {
        use std::path::Path;
        let p = |s: &str| ItemTarget::path(&Path::new(s));
        let u = |s: &str| ItemTarget::Url(Some(s.to_string()));
        let k = |s: &str| ItemTarget::Key(Some(s.to_string()));
        // A directory contains the files under it; `./` is nothing; `ab` is not under `a`.
        assert!(p("d/a").overlaps(&p("d/a/b")));
        assert!(p("d/./a").overlaps(&p("d/a")));
        assert!(!p("d/a").overlaps(&p("d/ab")));
        assert!(u("https://h/items").overlaps(&u("/items/7")));
        assert!(!u("/items/7").overlaps(&u("/items/8")));
        assert!(!k("q:1").overlaps(&k("q:2")));
        // A file and a service never alias; a URL and a key are taken to.
        assert!(!p("/items").overlaps(&u("/items")));
        assert!(u("/x").overlaps(&k("y")));
    }

    #[test]
    fn keys_without_display_overlap_everything() {
        struct Opaque;
        // Written as the macro writes it: the borrow picks `KeyText` over `NoKeyText`.
        #[allow(clippy::needless_borrow)]
        let shown = (&Key(&"k:1")).text();
        let hidden = (&Key(&Opaque)).text();
        assert_eq!(shown.as_deref(), Some("k:1"));
        assert_eq!(hidden, None);
        assert!(!keys_overlap(shown.clone(), Some("k:2".to_string())));
        assert!(keys_overlap(shown, hidden));
    }
}
