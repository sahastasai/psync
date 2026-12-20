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
        /* mutant: increment omitted */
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
        /* mutant: increment omitted */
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

/// Match and quantifier forms are separate probes, not assumptions on the clients.
#[cfg(feature = "match-probe")]
#[requires(counter.read() < u32::MAX)]
#[ensures(match result {
    Some(v) => v == old(counter.read()) && counter.read() == v + 1,
    None => false,
})]
pub fn matched(counter: &mut Counter) -> Option<u32> {
    let before = counter.read();
    counter.bump();
    #[cfg(feature = "vacuity")]
    prusti_assert!(counter.read() == before);
    Some(before)
}

#[cfg(feature = "quantifier-probe")]
#[requires(counter.read() < u32::MAX)]
#[ensures(forall(|i: u32| (i == old(counter.read())) ==> (counter.read() == i + 1)))]
pub fn quantified(counter: &mut Counter) {
    #[cfg(feature = "vacuity")]
    let before = counter.read();
    counter.bump();
    #[cfg(feature = "vacuity")]
    prusti_assert!(counter.read() == before);
}

#[cfg(all(test, not(feature = "vacuity")))]
mod tests {
    use super::*;
    // Concrete witnesses exercise valid pre-states; these are runtime tests,
    // not a Prusti proof or a check that a specification was encoded.
    const WITNESSES: [u32; 6] = [0, 1, 2, 37, u32::MAX - 2, u32::MAX - 1];

    #[test]
    fn inherent_witnesses() {
        for before in WITNESSES {
            let mut c = Counter { value: before };
            inherent(&mut c);
            assert_eq!(c.read(), before + 1);
        }
    }
    #[cfg(feature = "trait-probe")]
    #[test]
    fn trait_witnesses() {
        for before in WITNESSES {
            let mut c = Counter { value: before };
            via_trait(&mut c);
            assert_eq!(c.read(), before + 1);
        }
    }
    #[cfg(feature = "match-probe")]
    #[test]
    fn match_witnesses() {
        for before in WITNESSES {
            let mut c = Counter { value: before };
            assert_eq!(matched(&mut c), Some(before));
            assert_eq!(c.read(), before + 1);
        }
    }
    #[cfg(feature = "quantifier-probe")]
    #[test]
    fn quantifier_witnesses() {
        for before in WITNESSES {
            let mut c = Counter { value: before };
            quantified(&mut c);
            assert_eq!(c.read(), before + 1);
        }
    }
}
