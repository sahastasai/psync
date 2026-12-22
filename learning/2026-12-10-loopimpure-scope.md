# A counterexample refutes a universal claim, not every instance

## See it how it is

**Tested (source inspection):** dd9b33c added `verify/LoopImpure.lean` and its Lake root but
left it out of the README and reader's guide, with no permanent axiom prints. The theorem's
comment called R2 necessary without stating the quantifier. That invites confusing one
order-dependent body with all impure bodies.

The checked target is precise: two constructed completion orders yield different vectors,
so no single input-only function explains both. The documentation now gives those vectors,
names the declarations and preserves the open Rust-to-model boundary. Permanent axiom prints
feed the existing `scripts/check-axioms.sh` CI gate.

## See it better than it is

Ask “what am I taking for what?” Here, an existential counterexample was at risk of being read
as a universal classification. Write the quantified conclusion before naming a premise
necessary. Keep the example, theorem index and audit output together with the original proof.

## Make it how you see it

Completed in Sarasvati #503: index the witness, state its scope and add axiom audit coverage.
The verification command is `cd verify && lake env lean LoopImpure.lean`, followed by
`bash scripts/check-axioms.sh LOG` from the repository root; the board/checkpoint records the
actual result. Accepted limit: this documentation task does not discharge R2 for emitted Rust
or the separately blocked LoopGuard review (#316/#373). No new owner preference is inferred.
