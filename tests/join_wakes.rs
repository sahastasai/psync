//! What `join_all_bounded` is, as invariants: outputs in input order whatever order items finish
//! in; a wake reaches exactly the item it was for (an item is polled once per wake, plus its
//! first poll); a wake during an item's own poll is not lost; wakes from other threads work; at
//! most `bound` items are in flight.

use psync::__private::join_all_bounded;
use std::{
    cell::Cell,
    future::{Future, poll_fn},
    pin::pin,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

struct Flag(AtomicBool);
impl Wake for Flag {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::Release);
    }
}

/// Polls `f` whenever woken; between wakes, runs `idle` (the "reactor"), which must make progress.
fn block_on<F: Future>(f: F, mut idle: impl FnMut() -> bool) -> F::Output {
    let flag = Arc::new(Flag(AtomicBool::new(true)));
    let waker = Waker::from(flag.clone());
    let mut cx = Context::from_waker(&waker);
    let mut f = pin!(f);
    for _ in 0..10_000_000 {
        if flag.0.swap(false, Ordering::AcqRel) {
            if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
        } else {
            assert!(
                idle(),
                "hung: no wake pending and the reactor has nothing to do"
            );
        }
    }
    panic!("did not finish");
}

/// Pending until the reactor wakes it `waits` times; counts its polls.
fn waiter(
    queue: &Rc<std::cell::RefCell<Vec<Waker>>>,
    waits: u32,
    polls: Rc<Cell<u32>>,
    v: usize,
) -> impl Future<Output = usize> + use<> {
    let queue = queue.clone();
    let mut left = waits;
    poll_fn(move |cx| {
        polls.set(polls.get() + 1);
        if left == 0 {
            return Poll::Ready(v);
        }
        left -= 1;
        queue.borrow_mut().push(cx.waker().clone());
        Poll::Pending
    })
}

#[test]
fn each_item_is_polled_once_per_wake_and_outputs_keep_input_order() {
    for bound in [1, 2, 3, 8, 64] {
        let queue = Rc::new(std::cell::RefCell::new(Vec::<Waker>::new()));
        let n = 200usize;
        let polls: Vec<_> = (0..n).map(|_| Rc::new(Cell::new(0))).collect();
        // Waits vary so items finish out of order; the reactor wakes the newest waiter first.
        let waits = |i: usize| ((i * 7) % 5) as u32;
        let items = (0..n).map(|i| waiter(&queue, waits(i), polls[i].clone(), i));
        let q = queue.clone();
        let out = block_on(join_all_bounded(items, bound), move || {
            q.borrow_mut().pop().map(Waker::wake).is_some()
        });
        assert_eq!(out, (0..n).collect::<Vec<_>>(), "bound {bound}");
        for (i, p) in polls.iter().enumerate() {
            assert_eq!(
                p.get(),
                waits(i) + 1,
                "bound {bound}, item {i}: one poll per wake"
            );
        }
    }
}

#[test]
fn a_wake_during_its_own_poll_is_not_lost() {
    // `yield_now`-style: wake itself, return Pending, n times.
    let items = (0..50).map(|i| {
        let mut left = i % 4;
        poll_fn(move |cx| {
            if left == 0 {
                return Poll::Ready(i);
            }
            left -= 1;
            cx.waker().wake_by_ref();
            Poll::Pending
        })
    });
    let out = block_on(join_all_bounded(items, 4), || false);
    assert_eq!(out, (0..50).collect::<Vec<_>>());
}

#[test]
fn wakes_from_other_threads_reach_the_item() {
    let in_flight = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let handles = Arc::new(Mutex::new(Vec::new()));
    let items = (0..64).map(|i| {
        let (in_flight, peak, handles) = (in_flight.clone(), peak.clone(), handles.clone());
        let mut started = false;
        let done = Arc::new(AtomicBool::new(false));
        poll_fn(move |cx: &mut Context<'_>| {
            if done.load(Ordering::Acquire) {
                in_flight.fetch_sub(1, Ordering::AcqRel);
                return Poll::Ready(i);
            }
            if !started {
                started = true;
                let now = in_flight.fetch_add(1, Ordering::AcqRel) + 1;
                peak.fetch_max(now, Ordering::AcqRel);
                let (waker, done) = (cx.waker().clone(), done.clone());
                handles.lock().unwrap().push(std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_micros(50 * (64 - i as u64)));
                    done.store(true, Ordering::Release);
                    waker.wake();
                }));
            }
            Poll::Pending
        })
    });
    let out = block_on(join_all_bounded(items, 8), || {
        std::thread::yield_now();
        true
    });
    assert_eq!(out, (0..64).collect::<Vec<_>>());
    assert!(peak.load(Ordering::Acquire) <= 8, "bound respected");
    for h in handles.lock().unwrap().drain(..) {
        h.join().unwrap();
    }
}
