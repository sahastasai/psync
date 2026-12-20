//! `#[psync::graph(effects(read(io, hit, lock_buffer, logged, op, record)))]` keeps results and errors identical while overlapping independent waits.
//! Simulated I/O is pending for a number of executor polls; elapsed time is counted in polls.

// The helpers (io, hit, lock_buffer, logged, op, record) are timers standing in for reads. psync no longer takes a
// name without a verb as a read, so each function declares them: `effects(read(..))`.
// The functions below are inputs for the macro, written the way the code it rewrites is written:
// arithmetic it must keep, a vector built by pushes, a lock guard held across an await.
#![allow(
    clippy::identity_op,
    clippy::vec_init_then_push,
    clippy::await_holding_refcell_ref
)]
use psync::{Executor, graph};
use std::{
    cell::{Cell, RefCell},
    future::{Future, poll_fn},
    pin::pin,
    rc::Rc,
    task::Poll,
};

// The tests measure concurrency on purpose: how many simulated requests are in flight (`ACTIVE`,
// `PEAK`) and how many polls they took (`TICKS`). psync's schedules change these counters (that is
// what the tests assert), so they are observed state: certificates list them and prove the
// schedules equivalent on everything else.
thread_local! {
    #[psync::observed]
    static ACTIVE: Cell<usize> = const { Cell::new(0) };
    #[psync::observed]
    static PEAK: Cell<usize> = const { Cell::new(0) };
    #[psync::observed]
    static TICKS: Cell<u32> = const { Cell::new(0) };
}

/// A clock for the tests: counts polls of simulated I/O.
fn now() -> u32 {
    TICKS.get()
}

/// Pending for `ticks` polls, then returns `value`. Tracks how many are in flight.
async fn io<T>(ticks: u32, value: T) -> T {
    let mut left = ticks;
    let mut started = false;
    let mut value = Some(value);
    poll_fn(move |cx| {
        if !started {
            started = true;
            ACTIVE.set(ACTIVE.get() + 1);
            PEAK.set(PEAK.get().max(ACTIVE.get()));
        }
        if left == 0 {
            ACTIVE.set(ACTIVE.get() - 1);
            return Poll::Ready(value.take().expect("polled after completion"));
        }
        left -= 1;
        TICKS.set(TICKS.get() + 1);
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await
}

/// Run on psync's executor; returns the output, polls taken, and peak in-flight I/O.
fn run<T: 'static>(future: impl Future<Output = T> + 'static) -> (T, usize, usize) {
    PEAK.set(0);
    let executor = Executor::default();
    let out = Rc::new(RefCell::new(None));
    let polls = Rc::new(Cell::new(0));
    let (o, p) = (out.clone(), polls.clone());
    executor.spawn(1, async move {
        let mut future = pin!(future);
        let value = poll_fn(|cx| {
            p.set(p.get() + 1);
            future.as_mut().poll(cx)
        })
        .await;
        *o.borrow_mut() = Some(value);
    });
    executor.run_until_stalled();
    let value = out.borrow_mut().take().expect("finished");
    (value, polls.get(), PEAK.get())
}

const T: u32 = 10;

/// Execute the loops chapter's exact exercise 5 input against simulated reads.
mod loop_exercise {
    use super::*;

    struct Meta {
        size: u64,
    }

    struct Store {
        calls: Cell<usize>,
        completed: Cell<usize>,
        first_big: Option<usize>,
    }

    impl Store {
        async fn head(&self, key: &String) -> Meta {
            self.calls.set(self.calls.get() + 1);
            let i = key.parse::<usize>().unwrap();
            let size = if self.first_big.is_some_and(|first| i >= first) {
                101 + i as u64
            } else {
                1
            };
            let meta = io(if i % 2 == 0 { 2 } else { 1 }, Meta { size }).await;
            self.completed.set(self.completed.get() + 1);
            meta
        }
    }

    include!("../docs/research/exercise-audit-1668/loops/ex5.rs");

    async fn sequential(store: &Store, keys: &[String]) -> Option<u64> {
        for key in keys {
            let meta = store.head(key).await;
            if meta.size > 100 {
                return Some(meta.size);
            }
        }
        None
    }

    #[test]
    fn all_thousand_prefixes_finish_before_the_first_return() {
        for first_big_index in [Some(0), Some(517), None] {
            for rewritten in [false, true] {
                let ((value, calls, completed), _, peak) = run(async move {
                    let store = Store {
                        calls: Cell::new(0),
                        completed: Cell::new(0),
                        first_big: first_big_index,
                    };
                    let keys = (0..1000).map(|i| i.to_string()).collect::<Vec<_>>();
                    let value = if rewritten {
                        first_big(&store, &keys).await
                    } else {
                        sequential(&store, &keys).await
                    };
                    (value, store.calls.get(), store.completed.get())
                });
                assert_eq!(value, first_big_index.map(|i| 101 + i as u64));
                let expected = if rewritten {
                    1000
                } else {
                    first_big_index.map_or(1000, |i| i + 1)
                };
                assert_eq!((calls, completed), (expected, expected));
                assert_eq!(peak, if rewritten { 16 } else { 1 });
            }
        }
    }
}

// The proposal's graph_test: four leaves, two joins, one root (7 waits, depth 3).
async fn sequential_tree() -> u64 {
    let a = io(T, 1 * 2 + 1).await;
    let b = io(T, 2 * 2 + 1).await;
    let c = io(T, 3 * 2 + 1).await;
    let d = io(T, 4 * 2 + 1).await;
    let e = io(T, (a + b) * 2 + 1).await;
    let f = io(T, (c + d) * 2 + 1).await;
    io(T, (e + f) * 2 + 1).await
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn graph_tree() -> u64 {
    let a = io(T, 1 * 2 + 1).await;
    let b = io(T, 2 * 2 + 1).await;
    let c = io(T, 3 * 2 + 1).await;
    let d = io(T, 4 * 2 + 1).await;
    let e = io(T, (a + b) * 2 + 1).await;
    let f = io(T, (c + d) * 2 + 1).await;
    io(T, (e + f) * 2 + 1).await
}

#[test]
fn tree_overlaps_independent_waits() {
    let (seq, seq_polls, seq_peak) = run(sequential_tree());
    let (par, par_polls, par_peak) = run(graph_tree());
    assert_eq!(seq, par);
    assert_eq!((seq_peak, par_peak), (1, 4));
    // A wait of T polls hands over to the next in the same poll: 7 waits in sequence vs. 3 levels.
    assert_eq!(seq_polls, 7 * T as usize + 1);
    assert_eq!(par_polls, 3 * T as usize + 1);
}

// Per-item chains fuse: each a_i -> b_i runs as soon as its own a_i finishes.
#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn chains() -> (u32, u32) {
    let a1 = io(T, 1).await;
    let a2 = io(2 * T, 2).await;
    let b1 = io(2 * T, a1 + 10).await;
    let b2 = io(T, a2 + 10).await;
    (b1, b2)
}

#[test]
fn chains_do_not_wait_for_each_other() {
    let ((b1, b2), polls, peak) = run(chains());
    assert_eq!((b1, b2), (11, 12));
    assert_eq!(peak, 2);
    // Both chains take 3T; level barriers (a1 || a2, then b1 || b2) would take 2T + 2T.
    assert_eq!(polls, 3 * T as usize + 1);
}

#[derive(Debug, PartialEq)]
struct Error(&'static str);

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn first_error_wins(fail: [bool; 3]) -> Result<u32, Error> {
    let x = io(T, if fail[0] { Err(Error("x")) } else { Ok(1) }).await?;
    let y = io(T, if fail[1] { Err(Error("y")) } else { Ok(2) }).await?;
    io(T, if fail[2] { Err(Error("z")) } else { Ok(()) }).await?;
    Ok(x + y)
}

#[test]
fn errors_match_sequential_order() {
    assert_eq!(run(first_error_wins([false; 3])).0, Ok(3));
    assert_eq!(
        run(first_error_wins([false, true, true])).0,
        Err(Error("y"))
    );
    assert_eq!(
        run(first_error_wins([true, false, true])).0,
        Err(Error("x"))
    );
    assert_eq!(
        run(first_error_wins([false, false, true])).0,
        Err(Error("z"))
    );
    assert_eq!(run(first_error_wins([false; 3])).2, 3);
}

/// Records that it ran, then fails or succeeds after a wait.
async fn logged(log: &RefCell<Vec<u32>>, v: u32, fail: bool) -> Result<u32, Error> {
    log.borrow_mut().push(v);
    io(T, if fail { Err(Error("three")) } else { Ok(v) }).await
}

// `three` waits for two requests, so it runs a level after `four`. If `four` fails, its exit
// must not be replayed before `three` has run: sequential code runs `three` first, records it,
// and returns `three`'s error if both fail.
#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn exit_after_later_level(fail: [bool; 2], log: &RefCell<Vec<u32>>) -> Result<u32, Error> {
    let a = io(T, 1).await;
    let b = io(T, 2).await;
    logged(log, a + b, fail[0]).await?;
    let c = io(T, if fail[1] { Err(Error("four")) } else { Ok(4) }).await?;
    Ok(c)
}

#[test]
fn exits_wait_for_earlier_statements_in_later_levels() {
    for (fail, expected, ran) in [
        ([false, false], Ok(4), vec![3]),
        ([true, true], Err(Error("three")), vec![3]),
        ([false, true], Err(Error("four")), vec![3]),
        ([true, false], Err(Error("three")), vec![3]),
    ] {
        let log = Box::leak(Box::new(RefCell::new(Vec::new())));
        assert_eq!(
            run(exit_after_later_level(fail, log)).0,
            expected,
            "{fail:?}"
        );
        assert_eq!(*log.borrow(), ran, "{fail:?}");
    }
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn options(a: Option<u32>, b: Option<u32>) -> Option<u32> {
    let a = io(T, a).await?;
    let b = io(T, b).await?;
    Some(a + b)
}

#[test]
fn option_question_mark() {
    assert_eq!(run(options(Some(1), Some(2))).0, Some(3));
    assert_eq!(run(options(Some(1), None)).0, None);
    assert_eq!(run(options(Some(1), Some(2))).2, 2);
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn shadowing_and_mut() -> Vec<u32> {
    let x = io(T, 1).await;
    let mut v = io(T, vec![0]).await;
    let x = io(T, x + 1).await; // rebinds x: must follow the first
    v.push(x);
    v
}

#[test]
fn shadowing_and_mut_bindings() {
    let (v, _, peak) = run(shadowing_and_mut());
    assert_eq!(v, [0, 2]);
    assert_eq!(peak, 2);
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)), bound = 3)]
async fn fan_out(items: Vec<u32>) -> Result<Vec<u32>, Error> {
    let mut out = Vec::new();
    for item in items {
        let doubled = io(
            T,
            if item == 99 {
                Err(Error("bad item"))
            } else {
                Ok(item * 2)
            },
        )
        .await?;
        out.push(doubled);
    }
    Ok(out)
}

#[test]
fn loops_prefetch_in_order_with_a_bound() {
    let (out, polls, peak) = run(fan_out((1..=6).collect()));
    assert_eq!(out, Ok(vec![2, 4, 6, 8, 10, 12]));
    assert_eq!(peak, 3);
    assert!(
        polls < 3 * (T as usize + 1),
        "6 items in 2 waves, got {polls} polls"
    );
    assert_eq!(run(fan_out(vec![1, 99, 3])).0, Err(Error("bad item")));
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn carried(items: Vec<u32>) -> u32 {
    let mut total = 0;
    for item in items {
        let next = io(T, total + item).await; // reads what the previous iteration wrote
        total = next;
    }
    total
}

#[test]
fn loop_carried_dependency_stays_sequential() {
    let (total, _, peak) = run(carried(vec![1, 2, 3]));
    assert_eq!((total, peak), (6, 1));
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn pinned() -> u32 {
    let a = io(T, 1).await;
    #[psync::seq]
    let b = io(T, 2).await;
    a + b
}

#[test]
fn seq_marker_keeps_order() {
    assert_eq!(run(pinned()).2, 1);
}

struct Counter {
    hits: u32,
}
impl Counter {
    async fn hit(&mut self) -> u32 {
        io(T, ()).await;
        self.hits += 1;
        self.hits
    }
    // `&mut self` is a unique handle, so these stay ordered (and still compile).
    #[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
    async fn twice(&mut self) -> (u32, u32) {
        let a = self.hit().await;
        let b = self.hit().await;
        (a, b)
    }
}

#[test]
fn mutable_receiver_stays_sequential() {
    let ((a, b), _, peak) = run(async { Counter { hits: 0 }.twice().await });
    assert_eq!(((a, b), peak), ((1, 2), 1));
}

// ---- early exits inside concurrent nodes ----

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn early_return(stop: bool) -> Result<u32, Error> {
    let a = io(T, 1).await;
    if stop {
        return Ok(0);
    }
    let b = io(T, 2).await;
    Ok(a + b)
}

#[test]
fn return_is_performed_in_program_order() {
    assert_eq!(run(early_return(true)).0, Ok(0));
    assert_eq!(run(early_return(false)).0, Ok(3));
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn let_else_and_continue(items: Vec<Option<u32>>) -> Vec<u32> {
    let mut out = Vec::new();
    for item in items {
        let Some(found) = io(T, item).await else {
            continue;
        };
        if found == 0 {
            continue;
        }
        out.push(found);
    }
    out
}

#[test]
fn loop_exits_are_replayed_per_iteration() {
    let (out, _, peak) = run(let_else_and_continue(vec![Some(1), None, Some(0), Some(4)]));
    assert_eq!((out, peak), (vec![1, 4], 4));
}

// The kube discovery shape: a guarded await per item, writes to one field, reads of others.
// (A call on `self` itself would count as touching all of `self`; kube calls through a field.)
struct Mode {
    skip: u32,
}
impl Mode {
    fn is_queryable(&self, g: u32) -> bool {
        g != self.skip
    }
}
struct Discovery {
    client: u32,
    groups: Vec<(u32, u32)>,
    mode: Mode,
}
impl Discovery {
    #[graph(effects(read(io, hit, lock_buffer, logged, op, record)), bound = 8)]
    async fn run(mut self, all: Vec<u32>) -> Result<Self, Error> {
        self.groups.clear();
        for g in all {
            let key = g * 10;
            if self.mode.is_queryable(g) {
                let versions = io(
                    T,
                    if g == 99 {
                        Err(Error("bad group"))
                    } else {
                        Ok(self.client + g)
                    },
                )
                .await?;
                self.groups.push((key, versions));
            }
        }
        Ok(self)
    }
}

#[test]
fn guarded_loop_bodies_prefetch_with_field_sensitivity() {
    let new = || Discovery {
        client: 100,
        groups: vec![(0, 0)],
        mode: Mode { skip: 2 },
    };
    let (d, _, peak) = run(new().run(vec![1, 2, 3]));
    assert_eq!(d.unwrap().groups, vec![(10, 101), (30, 103)]);
    assert_eq!(peak, 2);
    assert_eq!(
        run(new().run(vec![1, 99, 3])).0.err(),
        Some(Error("bad group"))
    );
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn awaited_arguments(names: Vec<&'static str>) -> Vec<usize> {
    let mut lens = Vec::new();
    lens.push(io(T, names[0].len()).await);
    lens.push(io(T, names[1].len()).await);
    lens
}

#[test]
fn awaits_in_arguments_are_hoisted() {
    let (lens, _, peak) = run(awaited_arguments(vec!["a", "bcd"]));
    assert_eq!((lens, peak), (vec![1, 3], 2));
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn effects_keep_order() -> Vec<u32> {
    let mut log = Vec::new();
    log.push(1);
    let a = io(T, 2).await;
    log.push(a);
    let b = io(T, 3).await;
    log.push(b);
    log
}

#[test]
fn ordinary_statements_keep_their_order() {
    let (log, _, peak) = run(effects_keep_order());
    assert_eq!((log, peak), (vec![1, 2, 3], 2));
}

/// Pending once, like acquiring a contended lock.
async fn lock<'a>(
    state: &'a RefCell<Vec<&'static str>>,
) -> std::cell::RefMut<'a, Vec<&'static str>> {
    io(T, ()).await;
    state.borrow_mut()
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn lock_is_a_barrier(state: &RefCell<Vec<&'static str>>) -> usize {
    let before = io(T, 1).await;
    let mut guard = lock(state).await;
    guard.push("held");
    drop(guard);
    let after = io(T, 2).await;
    before + after
}

#[test]
fn locks_stay_in_place() {
    let state = Box::leak(Box::new(RefCell::new(Vec::new())));
    let (sum, _, peak) = run(lock_is_a_barrier(state));
    assert_eq!((sum, peak), (3, 1));
}

// ---- hints ----

struct Connection;
struct Context;
impl Context {
    fn pool(&self) -> Connection {
        Connection
    }
}
async fn read_row(_conn: &mut Connection, v: u32) -> Result<u32, Error> {
    io(T, Ok(v)).await
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn fresh_pool(context: &Context) -> Result<u32, Error> {
    #[psync::fresh]
    let pool = &mut context.pool();
    let a = read_row(pool, 1).await?;
    let b = read_row(pool, 2).await?;
    Ok(a + b)
}

#[test]
fn fresh_bindings_give_each_branch_its_own_value() {
    let context: &'static Context = Box::leak(Box::new(Context));
    assert_eq!(run(fresh_pool(context)).0, Ok(3));
    assert_eq!(run(fresh_pool(context)).2, 2);
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn deduplicated(keys: Vec<u32>) -> Vec<(u32, u32)> {
    let mut cache = std::collections::BTreeMap::new();
    #[psync::independent]
    for k in keys {
        if !cache.contains_key(&k) {
            let v = io(T, k * 2).await;
            cache.insert(k, v);
        }
    }
    cache.into_iter().collect()
}

#[test]
fn independent_loops_run_ahead_of_their_cache() {
    let (pairs, _, peak) = run(deduplicated(vec![1, 2, 3]));
    assert_eq!((pairs, peak), (vec![(1, 2), (2, 4), (3, 6)], 3));
}

// ---- loop fission ----

// mise's remote task cache: a dedupe set guards each upload.
#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn dedupe_then_upload(digests: Vec<u32>) -> Result<Vec<u32>, Error> {
    let mut published = std::collections::BTreeSet::new();
    let mut uploaded = Vec::new();
    for d in digests {
        if published.insert(d) {
            let receipt = io(T, if d == 99 { Err(Error("upload")) } else { Ok(d) }).await?;
            uploaded.push(receipt);
        }
    }
    Ok(uploaded)
}

#[test]
fn fission_runs_carried_state_first() {
    let (out, _, peak) = run(dedupe_then_upload(vec![1, 2, 1, 3]));
    assert_eq!((out, peak), (Ok(vec![1, 2, 3]), 3));
    assert_eq!(
        run(dedupe_then_upload(vec![1, 99, 3])).0,
        Err(Error("upload"))
    );
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn take_then_write(
    mut pending: std::collections::BTreeMap<u32, u32>,
    tables: Vec<u32>,
) -> Result<u32, Error> {
    let mut written = 0;
    for table in tables {
        let Some(batch) = pending.remove(&table) else {
            continue;
        };
        if batch == 0 {
            return Err(Error("empty batch"));
        }
        written += io(T, batch).await;
    }
    Ok(written)
}

#[test]
fn fission_defers_exits_until_earlier_items_finish() {
    let pending = |v: &[(u32, u32)]| {
        v.iter()
            .copied()
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let (out, _, peak) = run(take_then_write(
        pending(&[(1, 10), (2, 20), (3, 30)]),
        vec![1, 4, 2, 3],
    ));
    assert_eq!((out, peak), (Ok(60), 3));
    assert_eq!(
        run(take_then_write(pending(&[(1, 10), (2, 0)]), vec![1, 2])).0,
        Err(Error("empty batch"))
    );
}

// sqlx's `try_min_connections`: reserve sequentially, connect concurrently.
#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn fill_pool(min: usize) -> Vec<u32> {
    let mut size = 0;
    let mut idle = Vec::new();
    #[psync::independent]
    while size < min {
        let guard = size as u32;
        size += 1;
        idle.push(io(T, guard).await);
    }
    idle
}

#[test]
fn while_loops_split_with_a_hint() {
    let (idle, _, peak) = run(fill_pool(3));
    assert_eq!((idle, peak), (vec![0, 1, 2], 3));
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn scoped_lock(buffers: Vec<std::rc::Rc<RefCell<Vec<u32>>>>) -> u32 {
    let mut total = 0;
    for buffer in buffers {
        let taken = {
            let mut guard = lock_buffer(&buffer).await;
            std::mem::take(&mut *guard)
        };
        total += io(T, taken.iter().sum::<u32>()).await;
    }
    total
}
async fn lock_buffer(b: &RefCell<Vec<u32>>) -> std::cell::RefMut<'_, Vec<u32>> {
    io(T, ()).await;
    b.borrow_mut()
}

#[test]
fn critical_sections_inside_a_statement_may_move() {
    let buffers = (1..=3)
        .map(|i| std::rc::Rc::new(RefCell::new(vec![i, i])))
        .collect();
    let (total, _, peak) = run(scoped_lock(buffers));
    assert_eq!((total, peak), (12, 3));
}

// quickwit's delete planner: an early-`continue` guard between two per-item awaits.
#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn guard_then_search(splits: Vec<u32>) -> Result<(Vec<u32>, Vec<u32>), Error> {
    let mut with = Vec::new();
    let mut without = Vec::new();
    for split in splits {
        let tasks = io(T, if split % 3 == 0 { 0 } else { split }).await;
        if tasks == 0 {
            without.push(split);
            continue;
        }
        let matches = io(
            T,
            if split == 98 {
                Err(Error("leaf"))
            } else {
                Ok(split % 2 == 0)
            },
        )
        .await?;
        if matches {
            with.push(split);
        } else {
            without.push(split);
        }
    }
    Ok((with, without))
}

#[test]
fn exit_guards_let_later_awaits_run_ahead() {
    let (out, polls, peak) = run(guard_then_search((1..=6).collect()));
    assert_eq!(out, Ok((vec![2, 4], vec![1, 3, 5, 6])));
    assert_eq!(peak, 6);
    assert!(
        polls <= 2 * T as usize + 2,
        "two waits deep, got {polls} polls"
    );
    assert_eq!(run(guard_then_search(vec![1, 98])).0, Err(Error("leaf")));
}

// `kubectl get all`: groups, then each group's resources.
#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn nested(groups: Vec<Vec<u32>>) -> Result<Vec<u32>, Error> {
    let mut listed = Vec::new();
    for group in &groups {
        for resource in group {
            if *resource == 0 {
                continue;
            }
            let items = io(T, Ok::<_, Error>(*resource * 10)).await?;
            listed.push(items);
        }
    }
    Ok(listed)
}

#[test]
fn nested_loops_run_ahead_across_outer_items() {
    let (out, _, peak) = run(nested(vec![vec![1, 0, 2], vec![3], vec![4, 5]]));
    assert_eq!((out, peak), (Ok(vec![10, 20, 30, 40, 50]), 5));
}

// kube's `Discovery::run_aggregated`: two independent requests, the second inside a guard whose
// body writes the map the first request's loop also writes; `self` is moved out at the end.
struct Aggregated {
    client: u32,
    queryable: bool,
    groups: Vec<u32>,
}
impl Aggregated {
    #[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
    async fn run(mut self, fail_core: bool) -> Result<Self, Error> {
        self.groups.clear();
        let apis = io(T, Ok::<_, Error>(vec![self.client, self.client + 1])).await?;
        for g in apis {
            self.groups.push(g);
        }
        let core_key = self.client - 7;
        if self.queryable {
            let core = io(
                T,
                if fail_core {
                    Err(Error("core"))
                } else {
                    Ok(core_key)
                },
            )
            .await?;
            self.groups.push(core + core_key);
        }
        Ok(self)
    }
}

#[test]
fn guarded_branch_work_overlaps_and_borrows_end_before_moves() {
    let d = |queryable| Aggregated {
        client: 7,
        queryable,
        groups: vec![99],
    };
    let (out, polls, peak) = run(d(true).run(false));
    assert_eq!(out.map(|d| d.groups), Ok(vec![7, 8, 0]));
    assert_eq!(peak, 2);
    assert!(polls <= T as usize + 2, "one wait deep, got {polls} polls");
    assert_eq!(run(d(false).run(false)).0.map(|d| d.groups), Ok(vec![7, 8]));
    assert_eq!(
        run(d(true).run(true)).0.map(|d| d.groups),
        Err(Error("core"))
    );
}

// Timing code: a clock read measures the waits before it, so it must not move ahead of them.
#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn timed() -> (u32, u32) {
    let started = now();
    let a = io(T, 1).await;
    let waited = now() - started;
    let b = io(T, 2).await;
    (a + b, waited)
}

#[test]
fn clock_reads_stay_in_place() {
    let ((sum, waited), _, _) = run(timed());
    assert_eq!(sum, 3);
    assert!(
        waited >= T,
        "the clock was read before the wait finished: {waited}"
    );
}

// DataFusion's writer shutdown: a prefetched loop over boxed trait objects inside a future that
// must be `Send` (it is spawned). rustc cannot prove `Send` for an iterator adapter or a generic
// helper's future over such items, so psync creates the futures inline before awaiting them.
trait Finish {
    fn finish(&mut self)
    -> std::pin::Pin<Box<dyn Future<Output = Result<u32, Error>> + Send + '_>>;
}
struct Part(u32);
impl Finish for Part {
    fn finish(
        &mut self,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<u32, Error>> + Send + '_>> {
        let v = self.0;
        Box::pin(async move { Ok(v) })
    }
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn finish_all(parts: Vec<Box<dyn Finish + Send + Unpin>>, tag: String) -> Result<u32, Error> {
    let mut total = 0;
    for mut part in parts.into_iter() {
        let v = part.finish().await.map_err(|_| Error("finish"))?;
        assert!(!tag.is_empty());
        total += v;
    }
    Ok(total)
}

#[test]
fn prefetched_trait_objects_stay_send() {
    fn spawnable<F: Future + Send>(f: F) -> F {
        f
    }
    let parts: Vec<Box<dyn Finish + Send + Unpin>> = vec![Box::new(Part(1)), Box::new(Part(2))];
    let (out, _, _) = run(spawnable(finish_all(parts, "t".into())));
    assert_eq!(out, Ok(3));
}

// ---- effects on the outside world ----

/// A remote store: every call is one round trip, and the log records what reached the server.
struct Store {
    log: RefCell<Vec<String>>,
    fail: &'static str,
}
impl Store {
    fn new(fail: &'static str) -> &'static Store {
        Box::leak(Box::new(Store {
            log: RefCell::default(),
            fail,
        }))
    }
    async fn op(&self, verb: &str, key: &str) -> Result<u32, Error> {
        io(T, ()).await;
        self.log.borrow_mut().push(format!("{verb} {key}"));
        if key == self.fail {
            Err(Error("remote"))
        } else {
            Ok(key.len() as u32)
        }
    }
    async fn get(&self, key: &str) -> Result<u32, Error> {
        self.op("get", key).await
    }
    async fn delete(&self, key: &str) -> Result<u32, Error> {
        self.op("delete", key).await
    }
    async fn create(&self, key: &str) -> Result<u32, Error> {
        self.op("create", key).await
    }
    async fn upload(&self, key: &str) -> Result<u32, Error> {
        self.op("upload", key).await
    }
    async fn bump(&self, key: &str) -> Result<u32, Error> {
        self.op("bump", key).await
    }
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn recreate(store: &Store, name: &str) -> Result<u32, Error> {
    store.delete(name).await?;
    let n = store.create(name).await?;
    Ok(n)
}

#[test]
fn writes_to_one_service_keep_their_order() {
    let store = Store::new("");
    let (out, _, peak) = run(recreate(store, "pod"));
    assert_eq!((out, peak), (Ok(3), 1));
    assert_eq!(*store.log.borrow(), ["delete pod", "create pod"]);
}

// The store's log is the test's view of what reached the server, in the order psync sends it.
#[graph(
    effects(read(io, hit, lock_buffer, logged, op, record)),
    observe(store)
)]
async fn reads_then_one_write(store: &Store) -> Result<u32, Error> {
    let a = store.get("a").await?;
    let b = store.get("bb").await?;
    let c = store.create("ccc").await?;
    Ok(a + b + c)
}

#[test]
fn reads_overlap_but_writes_wait_for_earlier_exits() {
    let store = Store::new("");
    let (out, _, peak) = run(reads_then_one_write(store));
    // The two reads overlap; the write waits until both have not failed.
    assert_eq!((out, peak), (Ok(6), 2));
    let failing = Store::new("a");
    assert_eq!(run(reads_then_one_write(failing)).0, Err(Error("remote")));
    assert!(!failing.log.borrow().iter().any(|l| l.starts_with("create")));
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn upload_all(store: &Store, keys: Vec<&'static str>) -> Result<u32, Error> {
    let mut total = 0;
    for k in keys {
        total += store.upload(k).await?;
    }
    Ok(total)
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn upload_all_speculatively(store: &Store, keys: Vec<&'static str>) -> Result<u32, Error> {
    let mut total = 0;
    #[psync::speculate]
    for k in keys {
        total += store.upload(k).await?;
    }
    Ok(total)
}

#[test]
fn loop_writes_need_a_hint_to_run_past_a_failure() {
    let keys = vec!["a", "bad", "c", "d"];
    let store = Store::new("bad");
    let (out, _, peak) = run(upload_all(store, keys.clone()));
    assert_eq!((out, peak), (Err(Error("remote")), 1));
    assert_eq!(*store.log.borrow(), ["upload a", "upload bad"]);
    // With the hint, later uploads run ahead; the error is still the first one.
    let store = Store::new("bad");
    let (out, _, peak) = run(upload_all_speculatively(store, keys));
    assert_eq!((out, peak), (Err(Error("remote")), 4));
    assert_eq!(store.log.borrow().len(), 4);
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record), write(bump)))]
async fn bumps(store: &Store) -> Result<u32, Error> {
    let a = store.bump("x").await?;
    let b = store.bump("x").await?;
    Ok(a + b)
}

#[graph(strict)]
async fn strict_unknown(store: &Store) -> Result<u32, Error> {
    let a = store.get("a").await?;
    let b = store.op("mystery", "b").await?;
    Ok(a + b)
}

#[test]
fn declared_and_strict_effects_stay_ordered() {
    assert_eq!(run(bumps(Store::new(""))).2, 1);
    assert_eq!(run(strict_unknown(Store::new(""))).2, 1);
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn upload_all_in_order(store: &Store, keys: Vec<&'static str>) -> Result<u32, Error> {
    let mut total = 0;
    #[psync::seq]
    for k in keys {
        total += store.get(k).await?;
    }
    Ok(total)
}

#[test]
fn seq_on_a_loop_keeps_it_sequential() {
    let (out, _, peak) = run(upload_all_in_order(Store::new(""), vec!["a", "bb", "c"]));
    assert_eq!((out, peak), (Ok(4), 1));
}

// ---- yield injection ----

/// A CPU-bound loop that wakes a higher-priority task midway.
#[graph(
    effects(read(io, hit, lock_buffer, logged, op, record)),
    yield_every = 2
)]
async fn crunch(log: Rc<RefCell<Vec<&'static str>>>, urgent: psync::TaskHandle) {
    for i in 0..6 {
        if i == 1 {
            urgent.wake();
        }
        log.borrow_mut().push("step");
    }
}

#[test]
fn injected_yields_let_urgent_work_run_inside_long_loops() {
    let executor = Executor::default();
    let log = Rc::new(RefCell::new(Vec::new()));
    let l = log.clone();
    let mut started = false;
    // Sleeps until woken, then logs.
    let urgent = executor.spawn(
        9,
        poll_fn(move |_| {
            if !started {
                started = true;
                return Poll::Pending;
            }
            l.borrow_mut().push("urgent");
            Poll::Ready(())
        }),
    );
    executor.poll_once(); // the urgent task runs first and sleeps
    executor.spawn(1, crunch(log.clone(), urgent));
    executor.run_until_stalled();
    // Woken in step 2, the urgent task runs at the next yield point (the start of step 4, as
    // iterations 2, 4 and 6 begin with one), not after all 6 steps.
    assert_eq!(
        *log.borrow(),
        ["step", "step", "step", "urgent", "step", "step", "step"]
    );
}

/// Records `v` after a simulated request; returns nothing.
async fn record(log: &RefCell<Vec<u32>>, v: u32) {
    let v = io(T, v).await;
    log.borrow_mut().push(v);
}

// A loop body that ends in an await without `;` (as DataFusion's join fuzz tests are written).
#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn tail_await_loop(log: &'static RefCell<Vec<u32>>) {
    for x in [1u32, 2, 3] {
        let y = io(T, x * 10).await;
        record(log, y).await
    }
}

#[test]
fn loop_bodies_may_end_in_an_await() {
    let log = Box::leak(Box::new(RefCell::new(Vec::new())));
    run(tail_await_loop(log));
    assert_eq!(*log.borrow(), vec![10, 20, 30]);
}

// An await inside a binding's value is exposed: `extra` need not wait for `a`, which only
// `combine` reads. Earlier operands that are not pure still evaluate first.
fn combine(a: u32, b: u32) -> u32 {
    a * 100 + b
}

#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn await_inside_a_binding() -> (u32, Vec<u32>) {
    let mut order = Vec::new();
    let a = io(T, 1).await;
    let total = combine(a, io(T, 2).await);
    let pair = (
        {
            order.push(1);
            io(T, 3).await
        },
        io(T, 4).await,
    );
    order.push(2);
    (total + pair.0 + pair.1, order)
}

#[test]
fn awaits_inside_bindings_overlap() {
    let ((sum, order), polls, peak) = run(await_inside_a_binding());
    assert_eq!(sum, 102 + 3 + 4);
    assert_eq!(order, [1, 2]);
    // All four awaits start together: `io(T, 2)` beside `a`, and the pair's two awaits beside
    // each other. Without exposing them, `total` waits for `a` and the pair's awaits run in turn
    // (2T, peak 2); sequentially it is 4T.
    assert_eq!(peak, 4);
    assert_eq!(polls, T as usize + 1);
}

// The answer to an exercise in the book's chapter on the schedule: a crossing edge makes a level
// wait for all of its chains.
#[graph(effects(read(io, hit, lock_buffer, logged, op, record)))]
async fn crossing() -> (u32, u32) {
    let a1 = io(T, 1).await;
    let a2 = io(3 * T, 2).await;
    let b1 = io(3 * T, a1 + 10).await;
    let b2 = io(T, a1 + a2).await;
    (b1, b2)
}

#[test]
fn book_levels_wait_for_all_their_chains() {
    let ((b1, b2), polls, peak) = run(crossing());
    assert_eq!((b1, b2), (11, 3));
    assert_eq!(peak, 2);
    // a1 || a2 (3T), then b1 || b2 (3T): 6T. Starting b1 when a1 ends would give 4T.
    assert_eq!(polls, 6 * T as usize + 1);
}

// The answer to an exercise in the book's chapter on runtime support: a freed slot is refilled
// at once, outputs come back in input order, and an error does not stop the other items.
#[test]
fn book_bounded_join_refills_slots() {
    let items = [(3 * T, Ok(0)), (T, Err("one")), (T, Ok(2)), (T, Ok(3))];
    let (out, polls, peak) = run(psync::__private::join_all_bounded(
        items
            .into_iter()
            .map(|(t, v): (u32, Result<u32, &str>)| io(t, v)),
        2,
    ));
    assert_eq!(out, vec![Ok(0), Err("one"), Ok(2), Ok(3)]);
    assert_eq!(peak, 2);
    // Item 0 holds one slot for 3T; items 1, 2 and 3 take turns in the other: 3T, where batches
    // of two would take 4T. (After a refill the join polls the active futures again in the same
    // pass, so here, where a poll is a unit of time, the last item ends one poll early.)
    assert_eq!(polls, 3 * T as usize);
}

// Redis keys compared at run time: a GET and a SET of computed keys overlap when the keys differ,
// and run in order when they are one key. The stand-in `redis::cmd` reads at the end of its wait
// and writes at the start, so a SET overlapping a GET of its key would change what the GET returns.
mod redis {
    use std::cell::RefCell;
    use std::collections::HashMap;

    pub type Store = RefCell<HashMap<String, String>>;

    pub struct Cmd {
        name: &'static str,
        args: Vec<String>,
    }

    pub fn cmd(name: &'static str) -> Cmd {
        Cmd {
            name,
            args: Vec::new(),
        }
    }

    impl Cmd {
        pub fn arg(mut self, a: impl std::fmt::Display) -> Self {
            self.args.push(a.to_string());
            self
        }

        pub async fn query_async(self, store: &Store) -> Result<String, ()> {
            if self.name == "SET" {
                store
                    .borrow_mut()
                    .insert(self.args[0].clone(), self.args[1].clone());
                super::io(super::T, ()).await;
                return Ok(String::new());
            }
            super::io(super::T, ()).await;
            Ok(store
                .borrow()
                .get(&self.args[0])
                .cloned()
                .unwrap_or_default())
        }
    }
}

// The store's log is the test's view of what reached the server.
#[graph(
    effects(read(io, hit, lock_buffer, logged, op, record)),
    speculate,
    observe(store)
)]
async fn get_then_set(store: &redis::Store, a: &str, b: &str) -> Result<String, ()> {
    let old = redis::cmd("GET").arg(a).query_async(store).await?;
    redis::cmd("SET")
        .arg(b)
        .arg("new")
        .query_async(store)
        .await?;
    Ok(old)
}

#[test]
fn redis_keys_are_compared_at_run_time() {
    let go = |a: &'static str, b: &'static str| {
        run(async move {
            let store: redis::Store = Default::default();
            store.borrow_mut().insert("k1".into(), "old".into());
            store.borrow_mut().insert("k2".into(), "old".into());
            get_then_set(&store, a, b).await
        })
    };
    // Two keys: the commands overlap, and the GET still sees the old value of its own key.
    let (old, _, peak) = go("k1", "k2");
    assert_eq!((old.as_deref(), peak), (Ok("old"), 2));
    // One key: the SET waits for the GET, as written.
    let (old, _, peak) = go("k1", "k1");
    assert_eq!((old.as_deref(), peak), (Ok("old"), 1));
}
