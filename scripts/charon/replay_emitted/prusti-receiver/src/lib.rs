//! Isolate mutable receiver specs; this is not the emitted replay.
use prusti_contracts::*;

pub struct Counter {
    value: u32,
}
impl Counter {
    #[pure]
    pub fn read(&self) -> u32 {
        self.value
    }

    #[requires(self.read() < u32::MAX)]
    #[ensures(self.read() == old(self.read()) + 1)]
    pub fn bump(&mut self) {
        self.value += 1;
    }
}

pub trait Advance {
    #[pure]
    fn read(&self) -> u32;
    #[requires(self.read() < u32::MAX)]
    #[ensures(self.read() == old(self.read()) + 1)]
    fn advance(&mut self);
}

#[cfg(feature = "trait-probe")]
#[refine_trait_spec]
impl Advance for Counter {
    #[pure]
    fn read(&self) -> u32 {
        self.value
    }
    fn advance(&mut self) {
        self.value += 1;
    }
}

#[requires(counter.read() < u32::MAX)]
#[ensures(counter.read() == old(counter.read()) + 1)]
pub fn inherent(counter: &mut Counter) {
    #[cfg(feature = "vacuity")]
    let before = counter.read();
    counter.bump();
    #[cfg(feature = "vacuity")]
    prusti_assert!(counter.read() == before);
}

#[cfg(feature = "trait-probe")]
#[requires(counter.read() < u32::MAX)]
#[ensures(counter.read() == old(counter.read()) + 1)]
pub fn via_trait<C: Advance>(counter: &mut C) {
    #[cfg(feature = "vacuity")]
    let before = counter.read();
    counter.advance();
    #[cfg(feature = "vacuity")]
    prusti_assert!(counter.read() == before);
}
