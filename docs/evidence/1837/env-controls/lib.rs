#![allow(unexpected_cfgs)]
#[cfg(panini1837_foreign)]
compile_error!("foreign flags reached Cargo");
pub fn identity(x: u32) -> u32 { x }
