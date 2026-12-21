# #1790: semantic contracts for the synchronous Vec rest loop

## Hear it as it is

The activity requests “one semantic contract on the unchanged loop body
(first-error fold over distinct, repeated and two-error inputs) with a failing
negation probe and a body mutant, each control in its own target dir; or a
recorded unsupported boundary with exact diagnostics.” The authoritative base is
`d6f01249329e6444e51bb3212495d0cb9c6fc2ae` from #1737.

## Reflect

**Construal:** a verifier crash is not a semantic rejection. Closed input cases
can expose unsupported features but cannot prove the universal fold property.
The state observer must include writes before the first error, even on Err.
What am I taking for what? An unchanged included block is source identity for
that block, not a proof of the emitter or its library dependencies.

The Rust materializer `scripts/charon/replay_emitted/rest1790.rs` copies the
captured runtime and checks that the captured block equals the checked-in
emitted block. Three functions include that block with concrete, valid decoded
inputs and a carried state initially `[44]`. Contracts require exactly that
initial state, and specify both status and retained state:

| Case | Ready inputs | Status | Retained state |
|---|---|---|---|
| distinct | Ok(1), Ok(2), Ok(3) | Ok(()) | [44, 1, 2, 3] |
| repeated | Ok(5), Ok(5), Ok(5) | Ok(()) | [44, 5, 5, 5] |
| two_errors | Ok(1), Err(91), Err(92) | Err(91) | [44, 1] |

Negative controls negate the postcondition on the unchanged block. The body
mutant changes only `out.push(value)` to `out.push(0)`. All three controls have
separate native and Prusti target directories; each must compile natively before
execution. A valid native result requires all three positive cases to pass and
all three cases in each negative control to fail. Formal results must be read
separately from native results and from the probe driver's exit status.

## Make it real and checked

**Tested:** the materializer compiles, creates all nine case/control functions,
and `cmp` accepts both positive and negated blocks against the captured block.
Prusti/native execution receipts are pending. No semantic proof is claimed.

Reproduction (inside the lane's admitted trs job):

```sh
rustc --edition 2024 scripts/charon/replay_emitted/rest1790.rs -o /tmp/rest1790
/tmp/rest1790 prepare "$PWD" "$PWD/docs/evidence/1790/r1"
/tmp/rest1790 run "$PWD/docs/evidence/1790/r1" /tmp/rest1790-targets-UNIQUE
```

**Limits:** no production source changes, no trusted functions, no new library
axioms, no general loop contract, no Rust-to-Lean refinement and no `gen_ok`
closure. Existing #1737 decoder proofs and earlier finite tests are historical
evidence, not rerun results here. The quota-governed consultation selector failed
with `the rule has no [schedule]`; no child or independent review is claimed.
