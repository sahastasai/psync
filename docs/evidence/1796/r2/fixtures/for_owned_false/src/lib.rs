#![no_std]
#![allow(unused)]
use prusti_contracts::*;
extern crate alloc;
use alloc::vec::Vec;
#[ensures(false)]
pub fn f(items: Vec<u32>, mut out: Vec<u32>) -> Vec<u32> { for x in items { out.push(x); } out }
