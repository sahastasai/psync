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

**Open:** check `NeverRefine1737.lean` and its inhabited-payload/reachable-branch
controls through the strict axiom gate. The original V0 translation still fails;
no V0 Aeneas proof is claimed. The prior V1 replay/sequential theorem and its
21 axiom reports are recorded in `../aeneas-refine-20261219/README.md`.
Prusti semantic postconditions and their failing negation probe remain open.
No production emitter change or `gen_ok` acceptance follows.
