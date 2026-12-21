use prusti_contracts::*;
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



#[pure]
pub fn expected_distinct(r: &Result<(), u32>, out: &Vec<u32>) -> bool { (match r { Ok(()) => true, _ => false }) && out.len() == 4 && out[0] == 44 && out[1] == 1 && out[2] == 2 && out[3] == 3 }

#[requires(out.len() == 1 && out[0] == 44)]
#[ensures(!expected_distinct(&result, out))]
pub fn distinct(out: &mut Vec<u32>) -> Result<(), u32> {
    let __psync_items: Vec<Item> = vec![Ok((None, Some((1,)))), Ok((None, Some((2,)))), Ok((None, Some((3,))))];
    static __PSYNC_LOOP_SITE_2: rt::Site = rt::Site;
    include!("replay_block.rs");
    Ok(())
}

#[pure]
pub fn expected_repeated(r: &Result<(), u32>, out: &Vec<u32>) -> bool { (match r { Ok(()) => true, _ => false }) && out.len() == 4 && out[0] == 44 && out[1] == 5 && out[2] == 5 && out[3] == 5 }

#[requires(out.len() == 1 && out[0] == 44)]
#[ensures(!expected_repeated(&result, out))]
pub fn repeated(out: &mut Vec<u32>) -> Result<(), u32> {
    let __psync_items: Vec<Item> = vec![Ok((None, Some((5,)))), Ok((None, Some((5,)))), Ok((None, Some((5,))))];
    static __PSYNC_LOOP_SITE_2: rt::Site = rt::Site;
    include!("replay_block.rs");
    Ok(())
}

#[pure]
pub fn expected_two_errors(r: &Result<(), u32>, out: &Vec<u32>) -> bool { (match r { Err(e) => *e == 91, _ => false }) && out.len() == 2 && out[0] == 44 && out[1] == 1 }

#[requires(out.len() == 1 && out[0] == 44)]
#[ensures(!expected_two_errors(&result, out))]
pub fn two_errors(out: &mut Vec<u32>) -> Result<(), u32> {
    let __psync_items: Vec<Item> = vec![Ok((None, Some((1,)))), Ok((Some(rt::ResultResidual(91)), None)), Ok((Some(rt::ResultResidual(92)), None))];
    static __PSYNC_LOOP_SITE_2: rt::Site = rt::Site;
    include!("replay_block.rs");
    Ok(())
}

#[cfg(test)] mod tests { use super::*;
#[test] fn distinct_contract() { let mut out = vec![44]; let r = distinct(&mut out); assert!(!expected_distinct(&r, &out)); }
#[test] fn repeated_contract() { let mut out = vec![44]; let r = repeated(&mut out); assert!(!expected_repeated(&r, &out)); }
#[test] fn two_errors_contract() { let mut out = vec![44]; let r = two_errors(&mut out); assert!(!expected_two_errors(&r, &out)); }
}
