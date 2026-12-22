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
Job `j261221221636621-2482224-0` is terminal exit0 (probe completion only).
All three native controls compile; positive has 3 passed/0 failed, negative and
mutant each have 0 passed/3 failed (exit101). All three Prusti controls exit101
after `Checking rest_contract1790`; none is a semantic rejection.

**Measured:** the job used peak0.95GiB and 162 CPU-seconds. Exact Prusti errors
in each `r1/*-prusti.log` are:

- `[Prusti: invalid specification] use of impure function
  std::ops::Index::index in pure code is not allowed` (the element observer and
  initial-state precondition). Prusti explicitly says affected specifications
  are skipped.
- `[Prusti: unsupported feature] cannot encode function body distinct`
  (also repeated/two_errors): Prusti does not look inside
  `std::mem::MaybeUninit<[...; 3]>`, because it does not support unions. This
  originates in the fixture's `vec![...]` constructor, before loop verification.

**Missed:** I initially treated native-valid Vec indexing as a plausible pure
specification operation. The question “does the installed verifier support the
observation and setup, independently of the loop?” would have isolated this
earlier. These diagnostics establish an unsupported fixture boundary, not yet a
new conclusion about the loop body. Next isolate the same block with supplied
Vec arguments and a length-only postcondition, so construction and indexing do
not mask its encoding diagnostic. No semantic proof is claimed.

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

## Isolation result and acceptance

**Tested:** r2/source preserves captured replay_state and its included loop,
adding only #[ensures(out.len() >= old(out.len()))]. Inputs are supplied Vec
arguments, with no vector construction or element indexing in specifications.
Native tests check the same full status/state cases and pass3/3.
Job j261221224556954-3567234-0 is terminal101, actual Prusti101:

```
[Prusti: internal error] Prusti encountered an unexpected internal error
full_id: "invariant.not.established:insufficient.permission"
Loop invariant ... Vec_type(s_UInt_u32_type(), ... Global_type()) ...
might not hold on entry. There might be insufficient permission ...
```

Unabridged: r2/prusti.log. It contains Checking rest_isolation1790, no invalid
specification and no unsupported union diagnostic. **Measured:** peak0.65GiB,
60 CPU-seconds. The scheduler increased initial1CPU to2 after throttling.
This is an encoding failure, not a falsified length theorem or fold counterexample.

**Tested acceptance:** the activity's explicit alternative, a recorded unsupported
boundary with exact diagnostics, is satisfied. Formal value contracts, failing
formal negation/body controls and source-derived Lean refinement remain missing.
Native controls are killed; formal controls do not reach semantic verification.
No dual-gate verified deliverable is claimed. See [ledger](VERIFICATION.md).
