//! `labels` calls into `itoa`, a library: its summary leaves out the crate's internals, so the
//! certificate rests on that. `doubled` stays in the user's code: the compiler's facts alone.
//! `shared` clones a `bytes::Bytes`, which calls through its vtable's function pointer inside
//! `bytes`: under the same premise, as a `dyn` call there would be, not an unknown call.
//! `remaining` calls `bytes::Buf::remaining` in the user's generic `read_left`: a library's trait,
//! resolved over its implementations in the build (all in `bytes`), so under the premise too.

use psync::graph;

async fn read_label(n: u64) -> usize {
    let mut buf = itoa::Buffer::new();
    buf.format(n).len()
}

async fn read_shared(b: &bytes::Bytes) -> usize {
    b.clone().len()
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

#[graph]
pub async fn shared(b: bytes::Bytes) -> usize {
    let x = read_shared(&b).await;
    let y = read_shared(&b).await;
    x + y
}

async fn read_left(b: impl bytes::Buf) -> usize {
    b.remaining()
}

#[graph]
pub async fn remaining(b: &[u8]) -> usize {
    let x = read_left(&b[..]).await;
    let y = read_left(&b[1..]).await;
    x + y
}
