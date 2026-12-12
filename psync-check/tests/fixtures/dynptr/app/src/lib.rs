//! `totals` calls `Store::count` through `dyn` (in `fetch_count`). Its one implementation reads
//! `count.txt` and calls through a function pointer, which the compiler cannot see through: the
//! call is unknown, not just a read. Here the pointer writes `total.txt`, which `fetch_total`
//! reads, so overlapping the two (as their names allow) is not certified.

use psync::graph;

pub trait Store {
    fn count(&self) -> usize;
}

pub struct Disk {
    pub hook: fn(&str),
}

impl Store for Disk {
    fn count(&self) -> usize {
        let n = std::fs::read_to_string("count.txt").map_or(0, |s| s.len());
        (self.hook)("total.txt");
        n
    }
}

pub fn touch(path: &str) {
    let _ = std::fs::write(path, "1");
}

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
