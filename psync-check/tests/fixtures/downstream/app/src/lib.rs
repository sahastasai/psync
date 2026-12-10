//! What runs after a send or a spawn runs after the code before it. Overlapping a database read
//! with a later send lets the receiver write the database before the read completes, which the
//! original never does. The database here is a server reached over HTTP (an external service):
//! `rows` reads it with a literal GET, `insert` writes it with a POST.
//! - `relayed`: a read, then a send to a receiver whose code is not followed: kept in order.
//! - `spawned_writer`: a read, then a spawn of an async block that writes the database: its body
//!   is seen, and it writes: kept in order.
//! - `spawned_unseen`: a read, then a spawn of a future psync cannot see into: kept in order.
//! - `spawned_quiet`: a read, then a spawn of an async block that only counts: its body is seen
//!   and touches no external service: the two overlap.
//!
//! Code psync does not see may do anything, not only reach external services:
//! - `relayed_file`: a read of `totals.csv`, then a send to `file_writer`, which writes it: kept
//!   in order.
//! - `relayed_state`: a read of the static `TOTAL`, then a send to `state_writer`, which writes
//!   it: kept in order.

use http::Request;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A total the program keeps in memory.
pub static TOTAL: AtomicUsize = AtomicUsize::new(0);
use tokio::sync::mpsc::{Receiver, Sender, channel};

/// A database behind an HTTP API.
pub struct Db;

impl Db {
    pub async fn rows(&self) -> usize {
        Request::get("/rows").body(()).uri().len()
    }
    pub async fn insert(&self, n: usize) -> usize {
        Request::post("/rows").body(n).uri().len()
    }
}

/// The receiving loop: every message is written to the database.
pub async fn writer(db: Db, mut rx: Receiver<usize>) {
    while let Some(n) = rx.recv().await {
        db.insert(n).await;
    }
}

/// Starts the writer, and returns its channel.
pub fn start(db: Db) -> Sender<usize> {
    let (tx, rx) = channel(8);
    tokio::task::spawn(writer(db, rx));
    tx
}

#[psync::graph]
pub async fn relayed(db: &Db, tx: &Sender<usize>) -> usize {
    let n = db.rows().await;
    let sent = tx.send(7).await.is_ok();
    n + usize::from(sent)
}

/// Spawns a task that writes the database.
pub async fn launch_writer() -> bool {
    let handle = tokio::task::spawn(async move { Db.insert(7).await });
    std::mem::size_of_val(&handle) > 0
}

/// Spawns a future whose code psync does not see.
pub async fn launch(job: Pin<Box<dyn Future<Output = ()> + Send>>) -> bool {
    let handle = tokio::task::spawn(job);
    std::mem::size_of_val(&handle) > 0
}

/// Spawns a task that only counts.
pub async fn launch_counter(count: Arc<AtomicUsize>) -> bool {
    let handle = tokio::task::spawn(async move { count.fetch_add(1, Ordering::Relaxed) });
    std::mem::size_of_val(&handle) > 0
}

#[psync::graph]
pub async fn spawned_writer(db: &Db) -> usize {
    let n = db.rows().await;
    let started = launch_writer().await;
    n + usize::from(started)
}

#[psync::graph]
pub async fn spawned_unseen(db: &Db, job: Pin<Box<dyn Future<Output = ()> + Send>>) -> usize {
    let n = db.rows().await;
    let started = launch(job).await;
    n + usize::from(started)
}

#[psync::graph]
pub async fn spawned_quiet(db: &Db, count: Arc<AtomicUsize>) -> usize {
    let n = db.rows().await;
    let started = launch_counter(count).await;
    n + usize::from(started)
}

/// The receiving loop: every message is written to `totals.csv`.
pub async fn file_writer(mut rx: Receiver<usize>) {
    while let Some(n) = rx.recv().await {
        let _ = std::fs::write("totals.csv", n.to_string());
    }
}

/// The receiving loop: every message is added to `TOTAL`.
pub async fn state_writer(mut rx: Receiver<usize>) {
    while let Some(n) = rx.recv().await {
        TOTAL.fetch_add(n, Ordering::Relaxed);
    }
}

/// Reads `totals.csv`.
pub async fn read_totals() -> usize {
    std::fs::read_to_string("totals.csv").map_or(0, |s| s.len())
}

/// Reads `TOTAL`.
pub async fn total() -> usize {
    TOTAL.load(Ordering::Relaxed)
}

#[psync::graph]
pub async fn relayed_file(tx: &Sender<usize>) -> usize {
    let n = read_totals().await;
    let sent = tx.send(7).await.is_ok();
    n + usize::from(sent)
}

#[psync::graph]
pub async fn relayed_state(tx: &Sender<usize>) -> usize {
    let n = total().await;
    let sent = tx.send(7).await.is_ok();
    n + usize::from(sent)
}
