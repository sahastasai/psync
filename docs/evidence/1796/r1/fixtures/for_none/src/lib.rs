#![no_std]
#![allow(unused)]
use prusti_contracts::*;
extern crate alloc;
use alloc::vec::Vec;
pub fn f(items: Vec<u32>) { for _x in items {} }
