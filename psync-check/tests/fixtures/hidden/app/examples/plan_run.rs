//! Runs every function psync certifies in this crate, twice, in the directory given: the first run
//! creates the files the second reads. With `--features trace`, psync compares each run of a
//! rewritten region with the plan it embedded (P5, plan = run), and a run that differs panics.
//! Prints, per function, whether each call returned, failed or panicked.
//!
//! ```sh
//! cargo run --example plan_run --features trace -- DIR   # PSYNC_TRACE_LOG=FILE logs each region
//! ```

use std::cell::RefCell;
use std::future::Future;
use std::path::Path;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

/// Poll to completion: the fixture's futures only wait on each other, never on the outside.
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = future.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

/// The fixture's `Remote`, out of the library's sight.
struct Store;

impl app::guessed::Remote for Store {
    fn fetch_left(&self) -> std::pin::Pin<Box<dyn Future<Output = u32> + '_>> {
        Box::pin(async { 1 })
    }
    fn fetch_right(&self) -> std::pin::Pin<Box<dyn Future<Output = u32> + '_>> {
        Box::pin(async { 2 })
    }
}

impl app::guessed::Ledger for Store {
    fn commit(&self, n: u32) -> u32 {
        n
    }
}

fn main() {
    let dir = std::env::args().nth(1).expect("a directory");
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_current_dir(&dir).unwrap();
    let (src, dst) = (Path::new("src.txt"), Path::new("dst.txt"));
    std::fs::write(src, "data").unwrap();
    let log = RefCell::new(Vec::new());
    let journal = Mutex::new(Vec::new());
    let runs: Vec<(&str, Box<dyn Fn() -> String + '_>)> = vec![
        ("start", Box::new(|| format!("{:?}", block_on(app::start())))),
        ("login", Box::new(|| format!("{:?}", block_on(app::login(&app::Session))))),
        ("sizes", Box::new(|| format!("{:?}", block_on(app::sizes())))),
        ("shared", Box::new(|| format!("{:?}", block_on(app::shared(&log))))),
        ("snapshot", Box::new(|| format!("{:?}", block_on(app::snapshot(&app::FileStore))))),
        ("walk_then_read", Box::new(|| format!("{:?}", block_on(app::walk_then_read())))),
        ("tour", Box::new(|| format!("{:?}", block_on(app::tour())))),
        ("release", Box::new(|| format!("{:?}", block_on(app::release())))),
        ("boot", Box::new(|| format!("{:?}", block_on(app::boot())))),
        ("stash_both", Box::new(|| format!("{:?}", app::stash_both()))),
        ("stash_same", Box::new(|| format!("{:?}", app::stash_same()))),
        ("keep_both", Box::new(|| format!("{:?}", block_on(app::keep_both())))),
        ("keep_same", Box::new(|| format!("{:?}", block_on(app::keep_same())))),
        ("stash_tail", Box::new(|| format!("{:?}", app::stash_tail()))),
        ("thread_cache", Box::new(|| format!("{:?}", app::threads::thread_cache()))),
        ("thread_cache_first", Box::new(|| format!("{:?}", app::threads::thread_cache_first()))),
        ("peek_both", Box::new(|| format!("{:?}", app::exit_at::peek_both()))),
        (
            "get_then_put",
            Box::new(|| {
                let client = app::urls::Client;
                format!("{:?}", block_on(app::urls::get_then_put(&client, "https://h/a", "https://h/b")))
            }),
        ),
        (
            "both",
            Box::new(|| format!("{:?}", block_on(app::guessed::both(&Store)))),
        ),
        (
            "committed",
            Box::new(|| format!("{:?}", block_on(app::guessed::committed(&Store, &Store)))),
        ),
        (
            "read_then_write",
            Box::new(|| format!("{:?}", block_on(app::gated::read_then_write(src, dst)))),
        ),
        (
            "read_then_log",
            Box::new(|| format!("{:?}", block_on(app::gated::read_then_log(src, dst)))),
        ),
        (
            "two_gets",
            Box::new(|| format!("{:?}", block_on(app::requests::two_gets(&app::requests::Api)))),
        ),
        (
            "posted",
            Box::new(|| format!("{:?}", block_on(app::requests::posted(&app::requests::Api)))),
        ),
        (
            "chosen",
            Box::new(|| {
                let api = app::requests::Api;
                format!(
                    "{:?}",
                    block_on(app::requests::chosen(&api, http::Method::GET, http::Method::POST))
                )
            }),
        ),
        (
            "queued",
            Box::new(|| {
                let (tx, mut rx) = tokio::sync::mpsc::channel(4);
                let out = block_on(app::requests::queued(&app::requests::Queue(tx)));
                let mut sent = Vec::new();
                while let Some(r) = rx.try_recv() {
                    sent.push(r.uri().to_string());
                }
                format!("{out:?} sent {sent:?}")
            }),
        ),
        ("counted", Box::new(|| format!("{:?}", app::counted()))),
        ("journaled", Box::new(|| format!("{:?}", app::journaled()))),
        ("nested", Box::new(|| format!("{:?}", app::nested()))),
        ("appended", Box::new(|| format!("{:?}", app::appended(&journal)))),
        ("hit_and_miss", Box::new(|| format!("{:?}", app::hit_and_miss()))),
        ("probed", Box::new(|| format!("{:?}", app::probed()))),
    ];
    let mut differs = 0;
    for (name, run) in &runs {
        for round in 0..2 {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)) {
                Ok(out) => println!("{name} {round}: {out}"),
                Err(p) => {
                    let why = p
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                        .unwrap_or_default();
                    if why.contains("the run is not the plan") {
                        differs += 1;
                    }
                    println!("{name} {round}: panicked: {why}");
                }
            }
        }
    }
    if differs > 0 {
        eprintln!("plan_run: {differs} run(s) differ from their plan");
        std::process::exit(1);
    }
}
