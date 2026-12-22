#![no_std]
#![allow(unused)]
use prusti_contracts::*;
extern crate alloc;
use alloc::vec::Vec;
pub fn f(n: usize, out: &mut Vec<u32>) { let mut i = 0; while i < n { i += 1; } out.push(0); }
