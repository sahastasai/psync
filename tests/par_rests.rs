//! `#[psync::par]` on a `#[psync::stream]` loop: the rests ready in one poll run together on
//! threads (`verify/ParRests.lean`, `ParLoopRegion.agree_par`).

use psync::{Executor, graph};
use std::{
    cell::RefCell,
    future::{Future, poll_fn},
    pin::pin,
    rc::Rc,
    task::Poll,
};

/// Pending for `ticks` polls, then `i * 10`.
async fn fetch(i: usize, ticks: u32) -> usize {
    let mut left = ticks;
    poll_fn(move |cx| {
        if left == 0 {
            return Poll::Ready(i * 10);
        }
        left -= 1;
        cx.waker().wake_by_ref();
        Poll::Pending
    })
    .await
}

/// CPU work of `ms` milliseconds on the calling thread.
fn decode(ms: u64) -> u64 {
    let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    let mut n = 0u64;
    while std::time::Instant::now() < end {
        n = n.wrapping_add(1);
    }
    n.min(1)
}

fn run<T: 'static>(future: impl Future<Output = T> + 'static) -> T {
    let executor = Executor::default();
    let out = Rc::new(RefCell::new(None));
    let o = out.clone();
    executor.spawn(1, async move {
        *o.borrow_mut() = Some(pin!(future).await);
    });
    executor.run_until_stalled();
    out.borrow_mut().take().expect("finished")
}

/// Each rest writes its own item's file, with the thread it ran on.
#[graph(effects(read(fetch)))]
async fn rests_on_threads(ticks: Vec<u32>, dir: std::path::PathBuf) {
    #[psync::stream]
    #[psync::par]
    for (i, t) in ticks.into_iter().enumerate() {
        let v = fetch(i, t).await;
        let spun = decode(20);
        std::fs::write(
            dir.join(format!("{i}.txt")),
            format!("{v} {spun} {:?}", std::thread::current().id()),
        )
        .unwrap();
    }
}

#[test]
fn ready_rests_run_together_on_threads() {
    let dir = std::env::temp_dir().join(format!("psync-par-rests-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    run(rests_on_threads(vec![0; 4], dir.clone()));
    let mut threads = std::collections::BTreeSet::new();
    for i in 0..4 {
        let text = std::fs::read_to_string(dir.join(format!("{i}.txt"))).unwrap();
        let mut words = text.splitn(3, ' ');
        assert_eq!(words.next(), Some((i * 10).to_string().as_str()), "{text}");
        assert_eq!(words.next(), Some("1"), "{text}");
        threads.insert(words.next().unwrap().to_string());
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        threads.len() > 1,
        "every rest ran on one thread: {threads:?}"
    );
}

/// I/O of `ms` milliseconds: a thread sleeps, then wakes the task.
async fn io(ms: u64) {
    use std::sync::{Arc, Mutex};
    let state: Arc<Mutex<(bool, Option<std::task::Waker>)>> = Arc::new(Mutex::new((false, None)));
    let s = state.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        let mut g = s.lock().unwrap();
        g.0 = true;
        if let Some(w) = g.1.take() {
            w.wake();
        }
    });
    poll_fn(move |cx| {
        let mut g = state.lock().unwrap();
        if g.0 {
            Poll::Ready(())
        } else {
            g.1 = Some(cx.waker().clone());
            Poll::Pending
        }
    })
    .await
}

/// A query per table, then decoding its rows, which writes nothing another table's rest touches.
#[graph(bound = 4, effects(read(io)))]
async fn dump_streamed(tables: Vec<(u64, u64)>) {
    #[psync::stream]
    for (q, d) in tables {
        io(q).await;
        std::hint::black_box(decode(d));
    }
}

#[graph(bound = 4, effects(read(io)))]
async fn dump_on_threads(tables: Vec<(u64, u64)>) {
    #[psync::stream]
    #[psync::par]
    for (q, d) in tables {
        io(q).await;
        std::hint::black_box(decode(d));
    }
}

/// Wall time on psync's executor, blocking on wakes from the I/O threads.
fn time(future: impl Future<Output = ()> + 'static) -> std::time::Duration {
    let executor = Executor::default();
    let done = Rc::new(RefCell::new(false));
    let d = done.clone();
    let start = std::time::Instant::now();
    executor.spawn(1, async move {
        pin!(future).await;
        *d.borrow_mut() = true;
    });
    while !*done.borrow() {
        executor.run_until_stalled();
        std::thread::yield_now();
    }
    start.elapsed()
}

/// `cargo test --release --no-default-features --features std --test par_rests measure --
/// --ignored --nocapture`: 16 tables, bound 4, I/O and CPU per table in milliseconds.
#[test]
#[ignore]
fn measure() {
    for (q, d) in [(10, 10), (10, 2), (2, 10), (20, 5)] {
        let tables = vec![(q, d); 16];
        let streamed = time(dump_streamed(tables.clone()));
        let threads = time(dump_on_threads(tables));
        println!(
            "io {q} ms, cpu {d} ms: streamed {:.1} ms, on threads {:.1} ms",
            streamed.as_secs_f64() * 1e3,
            threads.as_secs_f64() * 1e3
        );
    }
}
