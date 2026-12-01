//! `labels` calls into `itoa`, a library: its summary leaves out the crate's internals, so the
//! certificate rests on that. `doubled` stays in the user's code: the compiler's facts alone.

use psync::graph;

async fn read_label(n: u64) -> usize {
    let mut buf = itoa::Buffer::new();
    buf.format(n).len()
}

async fn read_double(n: u64) -> u64 {
    n * 2
}

#[graph]
pub async fn labels() -> usize {
    let a = read_label(1).await;
    let b = read_label(22).await;
    a + b
}

#[graph]
pub async fn doubled() -> u64 {
    let a = read_double(1).await;
    let b = read_double(2).await;
    a + b
}
