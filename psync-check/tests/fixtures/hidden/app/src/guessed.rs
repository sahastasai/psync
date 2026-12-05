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

/// A ledger, implemented elsewhere (the `plan_run` example has one): what `commit` does is out of
/// the compiler's sight.
pub trait Ledger {
    fn commit(&self, n: u32) -> u32;
}

/// An entry of `n` in `ledger`: a user's function.
pub struct Entry<'a>(&'a dyn Ledger, u32);

pub fn open(ledger: &dyn Ledger, n: u32) -> Entry<'_> {
    Entry(ledger, n)
}

impl Entry<'_> {
    pub fn commit(&self) -> u32 {
        self.0.commit(self.1)
    }
}

/// The awaited value is the macro's binding once hoisted, but `open(..)` is the user's function
/// and `.commit()` the user's method, whose body calls the opaque `Ledger::commit`: a guess
/// decides it, whatever it was built from. (A rule that took any method on a value mentioning one
/// of psync's bindings as psync's own dropped it from the guesses.)
#[psync::graph]
pub async fn committed(remote: &dyn Remote, ledger: &dyn Ledger) -> u32 {
    let a = remote.fetch_left().await;
    let b = open(ledger, remote.fetch_right().await).commit();
    a + b
}
