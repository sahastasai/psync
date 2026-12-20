# Original replay and V1: the empty arm

**Tested:** trs job `j261219231546096-1923670-0`, exit0, runs
`cargo test --manifest-path scripts/charon/replay_emitted/Cargo.toml --test state --test never`
with `CARGO_TARGET_DIR=/mnt/ssd/targets/panini-1737/never-rust`. Both new tests and
the four existing state tests pass (`rust.log`).

The Rust compiler checks that `rt::resume` takes `core::convert::Infallible`.
The source test pins the copied runtime's empty-match body and requires the V1
fixture to equal the entire original replay block with exactly one replacement:
`Err(p) => rt::resume(p)` becomes `Err(p) => match p {}`. It rejects unchanged
source, a changed rest, and duplicate candidate arms. Hashes are in `source.sha256`.
The second test compares original, V1 and sequential **return plus carried vector**
on 1,023 bounded cases and one maximum-value/two-error case. This is finite evidence.
`state-gate.sh` now runs these tests on future checks.

**Construal:** the no-std rewrite inlines the exact `resume` body, on a branch
with no well-typed payload. This assumes safe, valid Rust values and the
experiment's no-panic boundary; it does not cover a std panic payload.

The governed read-only consult challenged source/model correspondence;
its response is retained in `consult.txt`. It supplies review observations,
not proof acceptance. Model-level empty-type equality does not certify the
Rust compiler, Charon extraction or Aeneas translation.

**Proved within the model/tested:** `NeverRefine1737.lean` adds four lemmas:
`resume_unreachable`, `resume_arm_eq_inline`, `empty_arm_congr` and
`resume_context_congr`. All 25 theorems (including the prior 21) pass the strict
axiom gate: only propext, Classical.choice, Quot.sound; `resume_unreachable`
needs no axioms. The original parser miscounted that zero-axiom report and
returned3; its failed log is retained. The parser now accepts Lean's explicit
zero-axiom form as well, without admitting new axioms.

**Tested:** `aeneas-refine-neg.sh` via trs `j261219235848491-2234976-0`, exit0,
accepts the control and rejects all seven mutants (see `lean-neg-summary.txt`
and per-case logs). The five prior controls still fail at their intended
proofs/axiom gate; the new inhabited-payload control fails empty elimination,
and a changed reachable Ok branch fails match congruence. The full command is
`bash scripts/charon/replay_emitted/aeneas-refine-neg.sh
/mnt/ssd/targets/panini-1737/aeneas-lean-r1/proj
/mnt/ssd/targets/panini-1737/never-neg-r1`, under trs interactive,10G,2CPU. The original V0 translation still fails;
no V0 Aeneas proof is claimed. The prior V1 replay/sequential theorem and its
21 axiom reports are recorded in `../aeneas-refine-20261219/README.md`.
Prusti clients for the library boundary now pass with two failing negation
probes (`../prusti-vec-20261219/README.md`); a semantic Prusti contract for the
unchanged whole replay remains open.
No production emitter change or `gen_ok` acceptance follows.
