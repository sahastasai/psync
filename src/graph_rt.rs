//! Runtime support for `#[psync::graph]` expansions. Not a public API: the macro's
//! generated code is the only intended caller, and these items may change freely.

#[cfg(feature = "std")]
extern crate std;

/// For generated code, which cannot name `alloc` itself.
pub use alloc::vec::Vec;
use alloc::{boxed::Box, sync::Arc, task::Wake};
use core::{
    future::Future,
    pin::Pin,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    task::{Context, Poll, Waker},
};

/// One branch of a concurrent join: a boxed future, its output, its panic, or nothing (taken).
///
/// A chain that panics is caught (wherever a panic can unwind: see `catch`), so the join runs every other chain of the level to
/// its end (except chains that only read and lie wholly after it, which it cuts: see
/// [`MaybeDone::cut`]), and the generated code resumes the panic at the statement that raised it, in program
/// order among the exits: the first panic or exit sequential code would hit wins. Unwinding out
/// of the join instead would cancel the other chains halfway, including writes that come
/// *before* the panicking statement in the program and that sequential code had finished.
pub enum MaybeDone<F: Future + Unpin> {
    Pending(F),
    Done(F::Output),
    Panicked(Payload),
    /// Dropped unfinished: an earlier chain's exit decided the result first (see
    /// [`MaybeDone::cut`]).
    Cut,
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
    /// Drop the chain's future if it has not finished. The join calls this on a chain that only
    /// reads once a chain wholly before it in the program has exited or panicked: sequential code
    /// would never run the chain's statements, and nothing uses what it read. A dropped read is
    /// harmless; the join never cuts a chain that writes.
    pub fn cut(&mut self) {
        if let MaybeDone::Pending(_) = self {
            *self = MaybeDone::Cut;
        }
    }
    /// [`MaybeDone::take_caught`], or `cut()`'s output for a chain that was cut (every slot
    /// empty: the code that would read them is never reached).
    pub fn take_caught_or(
        &mut self,
        cut: impl FnOnce() -> F::Output,
    ) -> Result<F::Output, Payload> {
        match self {
            MaybeDone::Cut => {
                *self = MaybeDone::Taken;
                Ok(cut())
            }
            _ => self.take_caught(),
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
        slots: Vec::new(),
        free: Vec::new(),
        running: 0,
        results: Vec::new(),
        bound: bound.max(1),
        tokens: 0,
        yielded: 0,
        parent: Arc::new(ParentWaker {
            lock: AtomicBool::new(false),
            waker: core::cell::UnsafeCell::new(None),
        }),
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
    /// Slots for items in flight. A slot keeps its box and waker for the next item, so a loop
    /// of `n` items allocates `min(n, bound)` boxes, not `n`.
    slots: Vec<Slot<I::Item>>,
    /// Slots whose item finished, ready for the next one.
    free: Vec<usize>,
    /// Items in flight.
    running: usize,
    results: Vec<Option<Result<<I::Item as Future>::Output, Payload>>>,
    bound: usize,
    /// Budget tokens held: one per active item beyond the first.
    tokens: usize,
    /// Results already handed out by [`JoinAllBounded::poll_next_in_order`].
    yielded: usize,
    /// Where the items' wakers forward a wake: the task polling this join.
    parent: Arc<ParentWaker>,
    /// With the `trace` feature, each started item's job key (0: not a loop's item).
    #[cfg(feature = "trace")]
    keys: Vec<u64>,
}

/// One item in flight, with a waker of its own: a wake polls this item only, not all `bound`.
struct Slot<F> {
    index: usize,
    future: Pin<Box<Option<F>>>,
    wake: Arc<SlotWake>,
    waker: Waker,
}

/// The task polling a join, as the items' wakers see it. Only that task stores it, and wakes from
/// other threads only clone it, so the lock is held for a clone at most.
struct ParentWaker {
    lock: AtomicBool,
    waker: core::cell::UnsafeCell<Option<Waker>>,
}

// SAFETY: `waker` is only touched while `lock` is held.
unsafe impl Sync for ParentWaker {}

impl ParentWaker {
    fn with<R>(&self, f: impl FnOnce(&mut Option<Waker>) -> R) -> R {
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
}

struct SlotWake {
    /// Set by a wake, cleared just before the item is polled: a wake during that poll is kept.
    woken: AtomicBool,
    parent: Arc<ParentWaker>,
}

impl Wake for SlotWake {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.woken.store(true, Ordering::Release);
        // Wake outside the lock: the task's waker may run arbitrary code.
        if let Some(w) = self.parent.with(|w| w.clone()) {
            w.wake();
        }
    }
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
        this.advance(cx);
        if this.running == 0 && this.iter.is_none() {
            let results = core::mem::take(&mut this.results);
            return Poll::Ready(results.into_iter().map(|r| r.expect("completed")).collect());
        }
        Poll::Pending
    }
}

impl<I> JoinAllBounded<I>
where
    I: Iterator,
    I::Item: Future,
{
    /// Start items up to the bound and poll the woken ones, until nothing more finishes.
    fn advance(&mut self, cx: &mut Context<'_>) {
        let this = self;
        // The items forward their wakes to whichever task polls the join now.
        this.parent.with(|w| match w {
            Some(w) if w.will_wake(cx.waker()) => {}
            _ => *w = Some(cx.waker().clone()),
        });
        loop {
            // Start new items up to the bound, so each starts as soon as a slot frees.
            while this.running < this.bound && this.iter.is_some() {
                // Beyond the first item in flight, each needs a token from the budget.
                let token = this.running > 0;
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
                let index = this.results.len();
                // With the `trace` feature, an item of a prefetched loop's join runs as its job.
                #[cfg(feature = "trace")]
                this.keys.push(crate::trace::loop_item(index));
                this.results.push(None);
                this.running += 1;
                match this.free.pop() {
                    Some(s) => {
                        let slot = &mut this.slots[s];
                        slot.index = index;
                        slot.future.set(Some(next));
                        // A new item is polled once before it can have been woken.
                        slot.wake.woken.store(true, Ordering::Relaxed);
                    }
                    None => {
                        let wake = Arc::new(SlotWake {
                            woken: AtomicBool::new(true),
                            parent: this.parent.clone(),
                        });
                        this.slots.push(Slot {
                            index,
                            future: Box::pin(Some(next)),
                            waker: Waker::from(wake.clone()),
                            wake,
                        });
                    }
                }
            }
            let before = this.running;
            let mut panicked = false;
            for (s, slot) in this.slots.iter_mut().enumerate() {
                // Only items woken since their last poll (or new ones) are polled again.
                if slot.future.is_none() || !slot.wake.woken.swap(false, Ordering::AcqRel) {
                    continue;
                }
                let mut item_cx = Context::from_waker(&slot.waker);
                let mut future = slot.future.as_mut().as_pin_mut().expect("in flight");
                #[cfg(feature = "trace")]
                let polled = crate::trace::enter(this.keys[slot.index], || {
                    catch::poll(&mut future, &mut item_cx)
                });
                #[cfg(not(feature = "trace"))]
                let polled = catch::poll(&mut future, &mut item_cx);
                let done = match polled {
                    Ok(Poll::Ready(output)) => Ok(output),
                    Ok(Poll::Pending) => continue,
                    Err(payload) => {
                        panicked = true;
                        Err(payload)
                    }
                };
                this.results[slot.index] = Some(done);
                // Dropped now, as soon as it finished (or panicked: it never runs again).
                slot.future.set(None);
                this.free.push(s);
                this.running -= 1;
            }
            // After a panic, start nothing new: the loop as written stops at that item.
            if panicked {
                this.iter = None;
            }
            // Keep one token per active item beyond the first.
            let keep = this.running.saturating_sub(1);
            if this.tokens > keep {
                give_tokens(this.tokens - keep);
                this.tokens = keep;
            }
            // Everything finished, or nothing did, so nothing new can start: wait for a wake.
            if (this.running == 0 && this.iter.is_none()) || this.running == before {
                return;
            }
        }
    }
}

impl<I> JoinAllBounded<I>
where
    I: Iterator,
    I::Item: Future,
{
    /// The next item's outcome in input order, as soon as that item has finished: the items
    /// after it keep running meanwhile. `None` after the last started item. A streamed loop
    /// (`#[psync::stream]`) runs each item's rest on it, so the rests overlap later prefixes.
    pub fn poll_next_in_order(
        &mut self,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<<I::Item as Future>::Output, Payload>>> {
        self.advance(cx);
        let next = self.yielded;
        if let Some(slot) = self.results.get_mut(next) {
            if let Some(r) = slot.take() {
                self.yielded += 1;
                return Poll::Ready(Some(r));
            }
            return Poll::Pending;
        }
        if self.running == 0 && self.iter.is_none() {
            return Poll::Ready(None);
        }
        Poll::Pending
    }
}

impl<I> JoinAllBounded<I>
where
    I: Iterator,
    I::Item: Future,
{
    /// Every item ready in order from the next one not yielded yet, at least one: the rests a
    /// streamed loop may run together on threads (`verify/ParRests.lean`, `pexec_sexec`).
    /// `None` once every item has been yielded.
    #[allow(clippy::type_complexity)]
    pub fn poll_ready_in_order(
        &mut self,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Vec<Result<<I::Item as Future>::Output, Payload>>>> {
        self.advance(cx);
        let mut batch = Vec::new();
        while let Some(r) = self.results.get_mut(self.yielded).and_then(Option::take) {
            self.yielded += 1;
            batch.push(r);
        }
        if !batch.is_empty() {
            return Poll::Ready(Some(batch));
        }
        if self.yielded >= self.results.len() && self.running == 0 && self.iter.is_none() {
            return Poll::Ready(None);
        }
        Poll::Pending
    }
}

/// [`JoinAllBounded::poll_ready_in_order`] as a future.
#[allow(clippy::type_complexity)]
pub async fn next_ready_in_order<I>(
    join: &mut JoinAllBounded<I>,
) -> Option<Vec<Result<<I::Item as Future>::Output, Payload>>>
where
    I: Iterator,
    I::Item: Future,
{
    core::future::poll_fn(|cx| join.poll_ready_in_order(cx)).await
}

/// [`JoinAllBounded::poll_next_in_order`] as a future.
pub async fn next_in_order<I>(
    join: &mut JoinAllBounded<I>,
) -> Option<Result<<I::Item as Future>::Output, Payload>>
where
    I: Iterator,
    I::Item: Future,
{
    core::future::poll_fn(|cx| join.poll_next_in_order(cx)).await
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
#[cfg(feature = "std")]
pub use crate::tails::{RunTail, TailBranch, TailCost, Tailed, join_tailed, poll_tailed, tailed};

/// Run a streamed loop's ready rests together, one job per item (`#[psync::par]` on a
/// `#[psync::stream]` loop): the first on this thread, the others on the pool. One `rest`, shared
/// by every job, so a rest that changes a local it captures does not compile: what the rests of
/// two items may share, they only read (`rr`, `verify/ParRests.lean`). Each job catches its own
/// panic; the first, in item order, is resumed once every job has finished.
#[cfg(feature = "std")]
pub fn par_rests<T: Send, F: Fn(T) + Sync>(items: Vec<T>, rest: &F) {
    let mut cells: Vec<Option<T>> = items.into_iter().map(Some).collect();
    let mut caught: Vec<Option<Payload>> = cells.iter().map(|_| None).collect();
    {
        let mut jobs: Vec<_> = cells
            .iter_mut()
            .zip(caught.iter_mut())
            .map(|(cell, err)| {
                move || {
                    let Some(item) = cell.take() else { return };
                    if let Err(p) =
                        std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| rest(item)))
                    {
                        *err = Some(p);
                    }
                }
            })
            .collect();
        let mut refs: Vec<&mut (dyn FnMut() + Send)> = jobs
            .iter_mut()
            .map(|j| j as &mut (dyn FnMut() + Send))
            .collect();
        par_run(&mut refs);
    }
    if let Some(p) = caught.into_iter().flatten().next() {
        resume(p);
    }
}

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
    url_texts_overlap(a.as_deref(), b.as_deref())
}

/// [`urls_overlap`] on borrowed text: the prefetched loop compares every pair of items, so it
/// must not copy two strings per pair.
pub fn url_texts_overlap(a: Option<&str>, b: Option<&str>) -> bool {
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
    let (a, b) = (path(a), path(b));
    let within = |long: &str, short: &str| {
        long.strip_prefix(short)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    within(a, b) || within(b, a)
}

/// Whether two Redis keys are one key. A key without text overlaps everything.
pub fn keys_overlap(a: Option<alloc::string::String>, b: Option<alloc::string::String>) -> bool {
    key_texts_overlap(a.as_deref(), b.as_deref())
}

/// [`keys_overlap`] on borrowed text.
pub fn key_texts_overlap(a: Option<&str>, b: Option<&str>) -> bool {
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
            (Path(a), Path(b)) => path_within(a, b) || path_within(b, a),
            (File(a), File(b)) => a.overlaps(b),
            (Path(_) | File(_), Path(_) | File(_)) => true,
            (Url(a), Url(b)) => url_texts_overlap(a.as_deref(), b.as_deref()),
            (Key(a), Key(b)) => key_texts_overlap(a.as_deref(), b.as_deref()),
            (Path(_) | File(_), _) | (_, Path(_) | File(_)) => false,
            _ => true,
        }
    }
}

/// `long.starts_with(short)` for paths normalized by [`ItemTarget::path`] (no `.`, no repeated or
/// trailing separator), without parsing components: the prefetched loop compares every pair of
/// items. Equal to `Path::starts_with` on such paths (tested exhaustively below).
#[cfg(feature = "std")]
fn path_within(long: &std::path::Path, short: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let (l, s) = (long.as_os_str().as_bytes(), short.as_os_str().as_bytes());
        if s.is_empty() {
            return true;
        }
        match l.strip_prefix(s) {
            None => false,
            Some(rest) => rest.is_empty() || rest[0] == b'/' || s.ends_with(b"/"),
        }
    }
    #[cfg(not(unix))]
    {
        long.starts_with(short)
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
    /// The fast path test equals `Path::starts_with` on every pair of normalized paths built from
    /// up to three components (including root, `.`, `..` and names that prefix each other).
    #[cfg(feature = "std")]
    #[test]
    fn path_within_equals_path_starts_with() {
        use std::path::{Path, PathBuf};
        use std::{format, string::String, vec, vec::Vec};
        let parts = ["/", "a", "ab", "..", ".", "b"];
        let mut paths: Vec<PathBuf> = vec![PathBuf::new()];
        let mut words: Vec<String> = vec![String::new()];
        for _ in 0..3 {
            let mut next = Vec::new();
            for w in &words {
                for p in parts {
                    next.push(if w.is_empty() || p == "/" {
                        format!("{w}{p}")
                    } else {
                        format!("{w}/{p}")
                    });
                    next.push(format!("{w}{p}/"));
                }
            }
            words.extend(next.iter().cloned());
            words.sort();
            words.dedup();
        }
        for w in &words {
            if let ItemTarget::Path(p) = ItemTarget::path(&Path::new(w)) {
                paths.push(p);
            }
        }
        paths.sort();
        paths.dedup();
        assert!(paths.len() > 100, "{} paths", paths.len());
        for a in &paths {
            for b in &paths {
                assert_eq!(path_within(a, b), a.starts_with(b), "{a:?} within {b:?}");
            }
        }
    }
}
