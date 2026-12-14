# Physical slot pool refines the abstract completion model

## See it how it is

Sarasvati #1596 related abstract states up to permutation, but the Rust pool
(storage slots reused through a `free` stack, with `Slot.index` holding the result
index) was still only hand-read. #1619 models the pool as `Option (index, input)`
slots plus `free`, and proves in `verify/LoopSlotPool.lean` that each pool step is
an abstract `LoopSlots.Step` up to `Rel` under `FreeOk`. The first gate run failed
for three local reasons: an under-determined existential endpoint, dot-notation
resolving `Rel.trans` in the wrong namespace, and `simp` destroying `omega` atoms
in the mutant. Each was fixed from the actual error.

## See it better than it is

The invariant was obvious from the code: free entries name distinct cleared slots.
Stating the mutant first (a free entry naming a live slot) would have fixed the
invariant before the proof. Giving the existential witness explicitly saves
one gate run.

## Make it how you see it

- State the pool invariant and its mutant together before the simulation proof.
- Give existential endpoints explicitly when a constructor's implicit arguments
  can't be inferred.
- Next: tie `FreeOk` to the Rust code (push on clear only), then model readiness.
