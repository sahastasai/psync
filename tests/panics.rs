//! A panic in one chain must not cancel the others: psync catches it, runs the level to its end,
//! and resumes it in program order among the exits, as sequential code would meet it.
//!
//! Before 2026-11-29 the panic unwound out of the join, dropping every other chain of the level
//! halfway, including a write that comes *before* the panicking statement in the program.
use std::{
    cell::{Cell, RefCell},
    future::{Future, poll_fn},
    panic::{AssertUnwindSafe, catch_unwind},
    pin::pin,
    task::{Context, Poll, Waker},
};

/// Poll to completion with a no-op waker (every simulated wait wakes itself).
fn block_on<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = future.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

/// Pending for `ticks` polls.
async fn wait(ticks: u32) {
    let mut left = ticks;
    poll_fn(move |cx| {
        if left == 0 {
            return Poll::Ready(());
        }
        left -= 1;
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await
}

#[derive(Default)]
struct Db {
    rows: RefCell<Vec<u32>>,
    fail: Cell<bool>,
}

#[derive(Debug, PartialEq)]
struct Error;

impl Db {
    /// A write that takes a few polls.
    async fn put_row(&self, row: u32) {
        wait(3).await;
        self.rows.borrow_mut().push(row);
    }
    /// A read that takes a few polls and may fail.
    async fn get_row(&self, row: u32) -> Result<u32, Error> {
        wait(3).await;
        if self.fail.get() { Err(Error) } else { Ok(row) }
    }
}

struct Cache;

impl Cache {
    /// A read that answers at once: nothing is cached.
    async fn get_value(&self, _key: u32) -> Option<u32> {
        None
    }
    /// A read: keys below 3 are cached.
    async fn get_entry(&self, key: u32) -> Option<u32> {
        wait(1).await;
        (key < 3).then_some(key)
    }
}

/// A prefetched loop: the lookups run ahead, the writes in order. Item 3's lookup panics.
#[psync::graph]
async fn loop_then_panic(db: &Db, cache: &Cache, keys: Vec<u32>) {
    for k in keys {
        let v = cache.get_entry(k).await.unwrap();
        db.put_row(v).await;
    }
}

/// `put_row` and `get_value` share a level; the unwrap panics while `put_row` is in flight.
#[psync::graph]
async fn write_then_panic(db: &Db, cache: &Cache) -> u32 {
    db.put_row(1).await;
    let v = cache.get_value(2).await.unwrap();
    v
}

/// `get_row` fails, so sequential code returns the error and never reaches the unwrap.
#[psync::graph]
async fn exit_then_panic(db: &Db, cache: &Cache) -> Result<u32, Error> {
    let a = db.get_row(1).await?;
    let v = cache.get_value(2).await.unwrap();
    Ok(a + v)
}

#[test]
fn earlier_write_finishes_before_the_panic() {
    let db = Db::default();
    let r = catch_unwind(AssertUnwindSafe(|| block_on(write_then_panic(&db, &Cache))));
    assert!(r.is_err(), "the unwrap still panics");
    // Sequential code finished the write before the unwrap panicked.
    assert_eq!(*db.rows.borrow(), [1]);
}

#[test]
fn earlier_exit_wins_over_a_later_panic() {
    let db = Db::default();
    db.fail.set(true);
    let r = catch_unwind(AssertUnwindSafe(|| block_on(exit_then_panic(&db, &Cache))));
    assert_eq!(
        r.ok(),
        Some(Err(Error)),
        "the error, as sequential code returns it"
    );
}

#[test]
fn the_panic_is_resumed_when_nothing_exits_first() {
    let db = Db::default();
    let r = catch_unwind(AssertUnwindSafe(|| block_on(exit_then_panic(&db, &Cache))));
    let payload = r.expect_err("the unwrap panics");
    let msg = payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    assert!(msg.contains("None"), "the original panic, resumed: {msg}");
}

#[test]
fn a_prefetched_panic_waits_for_the_items_before_it() {
    let db = Db::default();
    let r = catch_unwind(AssertUnwindSafe(|| {
        block_on(loop_then_panic(&db, &Cache, vec![1, 2, 3, 0]))
    }));
    assert!(r.is_err(), "item 3 still panics");
    // Sequential code wrote items 1 and 2 before item 3's lookup panicked.
    assert_eq!(*db.rows.borrow(), [1, 2]);
}
