pub fn enc(o: Result<u32, u32>) -> Item {
    Ok(match o {
        Ok(v) => (None, Some((v,))),
        Err(e) => (Some(rt::ResultResidual(e)), None),
    })
}