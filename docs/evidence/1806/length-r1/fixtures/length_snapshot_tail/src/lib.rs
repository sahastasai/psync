//! The emitted synchronous replay of `tests/loop_correspondence.rs::emitted` (#1737), as a plain
//! function. Its loop is `replay_block.rs`, sliced from psync-expand's output by `extract.py`.
//! `rt` copies the `psync::__private` items the block calls (src/graph_rt.rs at b2f4067); the no-std
//! `Payload = Infallible` variant is used, so this covers the no-panic case only.
#![no_std]
use prusti_contracts::*;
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

/// Retain the carried vector even on Err. The included replay block is unchanged.
#[ensures(out.len() >= old(out.len()))]
pub fn replay_state(__psync_items: Vec<Item>, out: &mut Vec<u32>) -> Result<(), u32> {
    let __entry_len = out.len(); // diagnostic snapshot #1806
    static __PSYNC_LOOP_SITE_2: rt::Site = rt::Site;
    include!("replay_block.rs");
    Ok(())
}


#[cfg(test)] mod tests {
    use super::*;
    use alloc::vec;
    #[test] fn distinct() {
        let mut out = vec![44];
        assert_eq!(replay_state([Ok(1), Ok(2), Ok(3)].map(enc).into(), &mut out), Ok(()));
        assert_eq!(out, [44, 1, 2, 3]);
    }
    #[test] fn repeated() {
        let mut out = vec![44];
        assert_eq!(replay_state([Ok(5), Ok(5), Ok(5)].map(enc).into(), &mut out), Ok(()));
        assert_eq!(out, [44, 5, 5, 5]);
    }
    #[test] fn two_errors() {
        let mut out = vec![44];
        assert_eq!(replay_state([Ok(1), Err(91), Err(92)].map(enc).into(), &mut out), Err(91));
        assert_eq!(out, [44, 1]);
    }
}
