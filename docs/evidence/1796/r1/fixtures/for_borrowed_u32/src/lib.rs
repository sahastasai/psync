#![no_std]
#![allow(unused)]
use prusti_contracts::*;
extern crate alloc;
use alloc::vec::Vec;
pub fn f(items: Vec<u32>, acc: &mut u32) { for x in items { *acc = x; } }
