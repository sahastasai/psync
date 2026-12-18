//! The emitted synchronous replay of `tests/loop_correspondence.rs::emitted` (#1737), as a plain
//! function. Its loop is `replay_block.rs`, sliced from psync-expand's output by `extract.py`.
//! `rt` copies the `psync::__private` items the block calls (src/graph_rt.rs at b2f4067); the no-std
//! `Payload = Infallible` variant is used, so this covers the no-panic case only.
#![no_std]
extern crate alloc;
use alloc::vec::Vec;

pub mod rt {
    pub struct Site;
    pub type Payload = core::convert::Infallible;
    pub fn resume(payload: Payload) -> ! {
        match payload {}
    }
    pub fn item_at(_site: &'static Site) {}
    pub fn exit_at<const REGION: usize, const POS: usize>() {}
    pub fn rest_at<const LOOP: usize, const REST: usize>(_site: &'static Site) {}
    pub fn prefix_at<const LOOP: usize, const PREFIX: usize>(_site: &'static Site) {}
    pub trait Branch {
        type Output;
        type Residual: Rethrow;
        fn branch(self) -> Result<Self::Output, Self::Residual>;
    }
    pub trait Rethrow {
        type Carrier;
        fn rethrow(self) -> Self::Carrier;
    }
    pub struct ResultResidual<E>(pub E);
    impl<T, E> Branch for Result<T, E> {
        type Output = T;
        type Residual = ResultResidual<E>;
        fn branch(self) -> Result<T, ResultResidual<E>> {
            self.map_err(ResultResidual)
        }
    }
    impl<E> Rethrow for ResultResidual<E> {
        type Carrier = Result<(), E>;
        fn rethrow(self) -> Result<(), E> {
            Err(self.0)
        }
    }
}

/// One joined prefix outcome as the emitted chain returns it: `(exit residual, live bindings)`.
pub type Item = Result<(Option<rt::ResultResidual<u32>>, Option<(u32,)>), rt::Payload>;

/// Decoder: the tuple the emitted prefix closure yields for `read_item(..).await?` with outcome `o`
/// (hand-read from expand.json: `Branch::branch` maps `Err(e)` to `ResultResidual(e)`).
pub fn enc(o: Result<u32, u32>) -> Item {
    Ok(match o {
        Ok(v) => (None, Some((v,))),
        Err(e) => (Some(rt::ResultResidual(e)), None),
    })
}

/// The actual emitted closure with the awaited read replaced by a supplied, ready outcome.
/// This boundary checks tuple construction; it does not implement the source's read_item.
pub async fn emitted_prefix(outcome: Result<u32, u32>) -> Item {
    static __PSYNC_LOOP_SITE_2: rt::Site = rt::Site;
    let read_item = |_item: u32, _delay: u32| core::future::ready(outcome);
    let prefix = include!("prefix_closure.rs");
    Ok(prefix((17, 0)).await)
}

/// Retain the carried vector even on Err. The included replay block is unchanged.
pub fn replay_state(__psync_items: Vec<Item>, out: &mut Vec<u32>) -> Result<(), u32> {
    static __PSYNC_LOOP_SITE_2: rt::Site = rt::Site;
    include!("replay_block.rs");
    Ok(())
}

/// The emitted replay, from carried state `out` (the source's `let mut out`) to the function's return.
pub fn replay(__psync_items: Vec<Item>, mut out: Vec<u32>) -> Result<Vec<u32>, u32> {
    static __PSYNC_LOOP_SITE_2: rt::Site = rt::Site;
    #[cfg(not(mutant))]
    include!("replay_block.rs");
    #[cfg(mutant)]
    include!("replay_block_mutant.rs");
    Ok(out)
}

/// The source loop's rest folded sequentially over the same outcomes: stop at the first Err.
pub fn sequential(outcomes: &[Result<u32, u32>], mut out: Vec<u32>) -> Result<Vec<u32>, u32> {
    for o in outcomes {
        out.push((*o)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn agree(os: &[Result<u32, u32>], out: Vec<u32>) -> bool {
        replay(os.iter().copied().map(enc).collect(), out.clone()) == sequential(os, out)
    }

    #[test]
    fn named_cases() {
        // distinct values, repeated values (pairing must not depend on value identity), two errors
        assert_eq!(
            replay([Ok(1), Ok(2), Ok(3)].map(enc).into(), vec![]),
            Ok(vec![1, 2, 3])
        );
        assert_eq!(
            replay([Ok(5), Ok(5), Ok(5)].map(enc).into(), vec![9]),
            Ok(vec![9, 5, 5, 5])
        );
        assert_eq!(
            replay([Ok(1), Err(91), Err(92)].map(enc).into(), vec![]),
            Err(91)
        );
        assert_eq!(replay([Err(92), Err(91)].map(enc).into(), vec![]), Err(92));
        assert_eq!(replay(vec![], vec![4]), Ok(vec![4]));
    }

    #[test]
    fn exhaustive_small() {
        let alphabet = [Ok(0), Ok(1), Err(7), Err(8)];
        let mut cases = 0u32;
        for n in 0..=4u32 {
            for code in 0..4u32.pow(n) {
                let os: Vec<_> = (0..n)
                    .map(|k| alphabet[(code / 4u32.pow(k) % 4) as usize])
                    .collect();
                for out in [vec![], vec![3]] {
                    assert!(agree(&os, out), "{os:?}");
                    cases += 1;
                }
            }
        }
        assert_eq!(cases, 2 * (1 + 4 + 16 + 64 + 256));
    }
}
