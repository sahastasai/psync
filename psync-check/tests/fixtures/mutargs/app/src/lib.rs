//! `peek` takes `&mut Tally` and only reads it; `bump` writes through it; `pair` passes a shared
//! reference to a `Cell`, which can be written without `&mut`. The facts' sixth column names the
//! arguments each callee writes through: `""`, `"0"` and `"1"`.

use psync::graph;
use std::cell::Cell;

pub struct Tally {
    pub n: u64,
}

pub fn peek(t: &mut Tally) -> u64 {
    t.n
}

pub fn bump(t: &mut Tally) -> u64 {
    t.n += 1;
    t.n
}

pub fn pair(a: u64, c: &Cell<u64>) -> u64 {
    c.set(a);
    a
}

#[graph]
pub async fn tally(t: &mut Tally, c: &Cell<u64>) -> u64 {
    let a = peek(t);
    let b = bump(t);
    let d = pair(a, c);
    a + b + d
}
