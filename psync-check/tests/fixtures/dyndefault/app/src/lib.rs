//! `totals` calls `Store::count` through `dyn` (in `fetch_count`). `Mem` overrides it with a body
//! that touches nothing; `Disk` keeps the trait's default, which writes `total.txt`. That file is
//! what `fetch_total` reads, so overlapping the two (as their names allow) is not certified: the
//! call's effects are those of every body it may run, the default's included.

use psync::graph;

pub trait Store {
    fn count(&self) -> usize {
        let _ = std::fs::write("total.txt", "1");
        0
    }
}

pub struct Mem;

impl Store for Mem {
    fn count(&self) -> usize {
        3
    }
}

pub struct Disk;

impl Store for Disk {}

async fn fetch_count(store: &dyn Store) -> usize {
    store.count()
}

async fn fetch_total() -> usize {
    std::fs::read_to_string("total.txt").map_or(0, |s| s.len())
}

#[graph]
pub async fn totals(store: &dyn Store) -> usize {
    let a = fetch_count(store).await;
    let b = fetch_total().await;
    a + b
}
