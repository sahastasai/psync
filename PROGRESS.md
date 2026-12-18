# Panini slot2: sarasvati #1737

**Tested, partial:** fresh-emitter capture and exact prefix/replay syntax checks;
exact copied Branch/Rethrow runtime images;46root+2legacy+4state tests, including
1,023 finite outcome/state cases. Six compiling semantic mutants fail the intended
state obligations; four still pass the old return-only tests. Candidate92d7fc4
contains those changes and receipts. Production emitter/runtime unchanged.

**Measured:** actual Prusti raw probe exits101 (Coroutine encoder plus Vec loop
permission); sync-only probe exits101 (Vec permission alone). No semantic
postcondition/negation success or Lean source-refinement theorem is claimed.
Existing12 runtime/model/emitter hashes match. Docs citation gate passes.
See scripts/charon/replay_emitted/FINDINGS.md and
[receipts](docs/evidence/1737/state-20261217/README.md).

## Blockers

- Formal proof remains open on this activity: establish semantic Rust contracts
  and failing negation controls for the actual source, resolve Vec loop ownership,
  then source-derived Lean value refinement with only the allowed axioms.
  This is research work, not an owner approval request or whole-activity block.
- One owned fresh Charon request, j261218050638328-5803-0, is queued on scheduler
  I/O admission as of2026-12-18T05:20Z. No extraction acceptance is claimed. Consume
  its actual terminal result; do not resubmit. Its script retains LLBC/source
  digests and the existing translator diagnostic if it reaches that point.

Next: consume that exact job and commit receipts; then address source-linked
value/ownership semantics. Distinct/repeated values and first input-error state
observation must remain acceptance cases. No runtime gen_ok, termination, panic,
production release or independent acceptance follows from the finite experiment.
