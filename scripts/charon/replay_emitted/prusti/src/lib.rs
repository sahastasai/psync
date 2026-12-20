//! Diagnostic contracts for the standard-library boundary, not full replay verification.
#![feature(allocator_api)]
use prusti_contracts::*;
use std::alloc::Allocator;
use std::vec::{IntoIter, Vec};

#[extern_spec]
impl<T, A: Allocator> Vec<T, A> {
    #[trusted]
    #[requires(self.len() < usize::MAX)]
    #[ensures(self.len() == old(self.len()) + 1)]
    #[ensures(self.as_slice()[old(self.len())] === value)]
    #[ensures(forall(|i: usize| (i < old(self.len())) ==> (&self.as_slice()[i] === old(&self.as_slice()[i]))))]
    fn push(&mut self, value: T);
}

#[extern_spec]
impl<T, A: Allocator> IntoIter<T, A> {
    #[trusted]
    #[pure]
    fn as_slice(&self) -> &[T];
}

#[extern_spec]
impl<T, A: Allocator> IntoIterator for Vec<T, A> {
    #[trusted]
    #[ensures(result.as_slice().len() == old(self.len()))]
    #[ensures(forall(|i: usize| (i < old(self.len())) ==> (&result.as_slice()[i] === old(&self.as_slice()[i]))))]
    fn into_iter(self) -> IntoIter<T, A>;
}

#[requires(out.len() < usize::MAX)]
#[ensures(out.len() == old(out.len()) + 1)]
#[ensures(out.as_slice()[old(out.len())] == value)]
pub fn push_once(out: &mut Vec<u32>, value: u32) {
    out.push(value);
    #[cfg(feature = "vacuity")]
    prusti_assert!(out.as_slice()[out.len() - 1] != value);
}

#[requires(out.len() < usize::MAX)]
#[ensures(result.as_slice().len() == old(out.len()) + 1)]
#[ensures(result.as_slice()[old(out.len())] == value)]
pub fn push_into_iter(mut out: Vec<u32>, value: u32) -> IntoIter<u32> {
    out.push(value);
    let iter = out.into_iter();
    #[cfg(feature = "vacuity")]
    prusti_assert!(iter.as_slice()[iter.as_slice().len() - 1] != value);
    iter
}
