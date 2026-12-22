# The emitted tuple is a separate proof boundary (#1701)

## See it how it is

**Measured:** at candidate 96a297c the runtime freshness manifest omitted the
loop emitter, chain builder and exit builder. The existing model slot/order
proofs cannot establish that generated bindings and residuals decode the same
item. **Construal:** treating those model proofs as gen_ok would conflate a
handwritten transition system with the emitted Rust. Added a source-cited replay
obligation to the existing runtime-boundary note and extended the existing Rust
freshness gate with all three source files and four negative controls.

## See it better than it is

Ask which artifact each arrow relates before proposing another abstract lemma.
Use the exact branch tree: the emitter moved from loops.rs to loops/mod.rs.
A freshness hash requests review on drift; it never certifies semantics.
**Missed:** the first governed consult request used the historical emitter path;
it timed out without findings. No independent review is claimed.

## Make it how you see it

Completed artifact: the bounded map and stronger freshness contract. **Tested:**
trs j261215180611947-2109876-0 terminal0/C1701_PASS on d3b7963; 43 tests pass
(38 graph, 2 emitter witnesses, 3 drift gates), eight changed-source negatives
and the missing-file negative rejected. Twelve pins and three explicit citations
resolve. Receipts: docs/evidence/1701/{gate.log,terminal.txt}. No fresh proof run.
Open engineering work: source-derived semantics of the single-prefix synchronous
replay, explicit tuple/state decoder, Lean fold theorem and Rust Prusti image
with negation probe. This remains separate from the real poll refinement,
footprint inference and termination. No production code or proof body changed.
