//! A region whose calls only their names decide (P1). `Remote` has no implementation in this
//! library, so the compiler cannot see what `fetch_left` and `fetch_right` do: its facts are
//! opaque, and the name's verb (`fetch` reads) runs the two calls at once. The schedule is
//! validated (P5) and its certificate checks, but `cargo psync cert` must list it as not
//! certified: a name can lie.

use std::future::Future;
use std::pin::Pin;

/// A remote store, implemented elsewhere (the `plan_run` example has one).
pub trait Remote {
    fn fetch_left(&self) -> Pin<Box<dyn Future<Output = u32> + '_>>;
    fn fetch_right(&self) -> Pin<Box<dyn Future<Output = u32> + '_>>;
}

#[psync::graph]
pub async fn both(remote: &dyn Remote) -> u32 {
    let a = remote.fetch_left().await;
    let b = remote.fetch_right().await;
    a + b
}
