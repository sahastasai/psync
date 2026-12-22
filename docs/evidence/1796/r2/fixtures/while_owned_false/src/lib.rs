#![no_std]
#![allow(unused)]
use prusti_contracts::*;
extern crate alloc;
use alloc::vec::Vec;
#[ensures(false)]
pub fn f(n: usize, mut out: Vec<u32>) -> Vec<u32> { let mut i = 0; while i < n { out.push(1); i += 1; } out }
