//! The user's crate, wherever it sits.

pub fn label(n: u64) -> String {
    let mut buf = itoa::Buffer::new();
    helper::wrap(buf.format(n))
}
