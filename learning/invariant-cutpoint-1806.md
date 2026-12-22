# A loop invariant belongs to a program point (#1806)

## See it how it is

**Tested:** after #1796 removed an internal mutable-state permission diagnostic,
I expected `i <= n` inside `while i < n` to suffice for safe increment. In #1806
scalar-r1 and the combined-head control it did not: Prusti reported overflow.
The original assignment mutant failed for that same reason, so it did not count
as a semantic rejection. Moving the combined state/bound invariant after the
increment passed without a new precondition. Then negation failed its assertion,
the assignment mutant failed the invariant and the same native state test, and
omitting the state clause failed the postcondition. Evidence and commands:
[1806 README](../docs/evidence/1806/README.md).

## See it better than it is

**Construal:** I took a mathematical invariant formula for a verifier fact at
any point in the loop. Ask both “what relation holds?” and “where is it cut?”
A negative control is useful only if the positive passes and the failure names
the intended obligation. An unrelated arithmetic error is not that evidence.

## Make it how you see it

**Completed/tested:** retain failed sources/logs; compare combined, strict-head,
explicit-MAX and tail invariants; keep arithmetic checks on; require semantic
failure diagnostics and a native state mismatch from the mutation. The emitted
copies erase to the captured source, but all proposed length invariants still
fail. The ledger keeps Prusti scalar acceptance separate from missing Lean and
full-source refinement. No new owner preference or permission is inferred.

**Open:** isolate push/length framing from runtime calls and early Result exits
in Sarasvati #1808 (registered, not started). No production emitter change follows from diagnostic
copy acceptance. Use the same positive/negation/body-mutation discipline if a
length property becomes checkable.
