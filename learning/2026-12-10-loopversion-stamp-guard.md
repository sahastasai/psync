# A guard that compares a stamp instead of recomputing (board #535)

## See it how it is
LoopGuard proved the prefetch safe under a guard that recomputes the prefix at use. Its own scope
note says the recompute costs the read that the prefetch was meant to hide. LoopVersion models the
cheap guard: the buffer stores `(value, σ s)`, and the value is kept iff the stamp is unchanged.
The premise is not about the loop. It is about the buffer: `Honest`, every buffered value equals
the prefix on every state with that stamp. Steps never write the buffer, so `Honest` is the
LaneInv invariant, and `stamp_prefetch_correct` follows from `family_inv`. Tested: `lake env lean`
rc 0; `scripts/lean-gate.sh` rc 0 with 42 axiom results OK; the three new theorems use no axioms.
Mutant: a stamp blind to the location the prefix reads gives 1 where the spec gives 2.

## See it better than it is
"A version number makes the guard cheap" was a construal until the premise had a name. The
theorem turns it into a checkable obligation, `Covers σ f`: equal stamps mean equal prefix values.

## Make it how you see it
The emitter (P5, `gen_ok`, OPEN) must bump a version on every write to a read location. That is
the Rust-side obligation that discharges `Covers`. It should be tested with the blind-stamp mutant.
