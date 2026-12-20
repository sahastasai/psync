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

#[cfg(feature = "next-probe")]
#[extern_spec]
impl<T, A: Allocator> Iterator for IntoIter<T, A> {
    #[trusted]
    #[ensures(match result {
        None => old(self.as_slice().len()) == 0 && self.as_slice().len() == 0,
        Some(ref value) => old(self.as_slice().len()) > 0
            && self.as_slice().len() == old(self.as_slice().len()) - 1
            && (value === old(&self.as_slice()[0])),
    })]
    #[ensures(forall(|i: usize| (i < self.as_slice().len()) ==>
        (&self.as_slice()[i] === old(&self.as_slice()[i + 1]))))]
    fn next(&mut self) -> Option<T>;
}

#[extern_spec]
impl<T, A: Allocator> IntoIterator for Vec<T, A> {
    #[trusted]
    #[ensures(result.as_slice().len() == old(self.len()))]
    #[ensures(forall(|i: usize| (i < old(self.len())) ==> (&result.as_slice()[i] === old(&self.as_slice()[i]))))]
    fn into_iter(self) -> IntoIter<T, A>;
}

