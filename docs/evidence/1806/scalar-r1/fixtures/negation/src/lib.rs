#![no_std]
use prusti_contracts::*;
#[ensures(n == 0 || *acc == 1)]
pub fn f(n: usize, acc: &mut u32) {
    let mut i = 0;
    while i < n {
        body_invariant!(i <= n);
        body_invariant!(i == 0 || *acc == 1);
        *acc = 1;
        i += 1;
    }
    prusti_assert!(!(n == 0 || *acc == 1));
}
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn observable_state() {
        for n in [0, 1, 2, 17, 255] {
            for initial in [0, 7, u32::MAX] {
                let mut acc = initial;
                f(n, &mut acc);
                assert_eq!(acc, if n == 0 { initial } else { 1 });
            }
        }
    }
}
