use prusti_contracts::*;
pub mod rt {
pub struct ResultResidual<E>(pub E);
pub type Payload = core::convert::Infallible;
}
pub type Item = Result<(Option<rt::ResultResidual<u32>>, Option<(u32,)>), rt::Payload>;
/// The same input value/error must inhabit precisely the corresponding tuple arm.
#[pure]
pub fn encodes(o: Result<u32, u32>, encoded: &Item) -> bool {
    match (o, encoded) {
        (Ok(v), Ok((None, Some((w,))))) => v == *w,
        (Err(e), Ok((Some(rt::ResultResidual(f)), None))) => e == *f,
        _ => false,
    }
}

/// No precondition: every u32 success and error is an admitted input.
#[cfg(feature = "vacuity")]
pub fn negated_decoder(o: Result<u32, u32>) {
    let encoded = enc(o);
    prusti_assert!(!encodes(o, &encoded));
}

#[pure]
#[ensures(encodes(o, &result))]
pub fn enc(o: Result<u32, u32>) -> Item {
    Ok(match o {
        Ok(v) => (None, Some((v,))),
        Err(e) => (Some(rt::ResultResidual(e)), None),
    })
}
