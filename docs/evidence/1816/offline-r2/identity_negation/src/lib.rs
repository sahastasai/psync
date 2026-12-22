#![no_std]
use prusti_contracts::*;
extern crate alloc;
use alloc::vec::Vec;
#[ensures(result.len() >= old(out.len()))]
pub fn f(mut out: Vec<u32>, value: u32) -> Vec<u32> {
    let entry = out.len();
    let _ = value;
    prusti_assert!(out.len() < entry);
    out
}

#[cfg(test)] mod tests {
    use super::*;
    use alloc::vec;
    #[test] fn observable_state() {
        for initial in [vec![44], vec![], vec![44, 45, 46]] {
            for value in [0, 1, u32::MAX] {
                let mut out = Vec::with_capacity(initial.len() + 4);
                out.extend_from_slice(&initial);
                let mut expected = initial.clone();
                let _ = value;
                let out = f(out, value);
                assert!(out.len() >= initial.len(), "length decreased");
                assert_eq!(out, expected);
            }
        }
    }
}
