#![no_std]
#![allow(unused)]
use prusti_contracts::*;
extern crate alloc;
use alloc::vec::Vec;
pub fn f(n: usize, acc: &mut u32) { let mut i = 0; while i < n { body_invariant!(true); *acc = 1; i += 1; } }
