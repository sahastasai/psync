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
