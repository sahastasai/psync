# #1806: place the invariant at the statement it describes

## Hear it as it is

The authorized fallback follows #1796's measured permission failure. Its request
is to check an explicit mutable-loop invariant with semantic negation and mutation
controls, then try an annotation-only copy of the emitted replay. The original
emitter and captured replay remain unchanged.

**Reported baseline (#1796):** implicit mutable-state loop invariants produced
`invariant.not.established:insufficient.permission`; `body_invariant!(true)`
removed that internal error in the scalar case, but arithmetic overflow remained.

## Reflect

What am I taking for what? An invariant's formula and its program point together
define the obligation. I initially treated `i <= n` as sufficient at any point
inside `while i < n`. **Tested:** it was insufficient immediately before the
increment in this installed Prusti. Combining the two clauses did not fix that.
The failed positive and overflow-only mutant rejection are retained in
[the missed entry](MISSED.md), not counted as a semantic proof.

**Construal:** cutting verification at an invariant inside the loop can forget a
previous guard. At the body head `i < n` describes the current point. After the
increment `i <= n` describes the new point; the next iteration reevaluates the
guard. This explains the measured placement experiment, rather than establishing
an implementation theorem about Prusti.

## Make it real and checked

The Rust [runner](../../../scripts/charon/replay_emitted/invariant1806.rs) creates
separate Cargo crates and separate native/Prusti targets. Every Prusti invocation
sets `PRUSTI_CHECK_OVERFLOWS=true`. No fixture has a trusted function or an added
precondition. Sources, lockfiles, native logs and Prusti logs are retained by run.

**Tested: placement experiment (`explore-r2`).** All four native implementations
pass 15 state cases (`n` in 0,1,2,17,255 crossed with initial state 0,7,u32::MAX).
The combined head invariant `i <= n && (i == 0 || *acc == 1)` fails overflow.
The strict head bound `i < n`, explicit head bound `i < usize::MAX && i <= n`,
and tail invariant `i <= n && (i == 0 || *acc == 1)` each pass Prusti.
The current runner selects the tail form: no new precondition is needed.

**Tested: semantic contract and controls (`scalar-r3`).**

```rust
#[ensures(n == 0 || *acc == 1)]
pub fn f(n: usize, acc: &mut u32) {
    let mut i = 0;
    while i < n {
        *acc = 1;
        i += 1;
        body_invariant!(i <= n && (i == 0 || *acc == 1));
    }
}
```

| Fixture | Native | Prusti | Accepted interpretation |
| --- | --- | --- | --- |
| positive | 15 state cases pass | 0 | Contract accepted, overflow checking on |
| negation after loop | compiles | 101, asserted expression | Negated conclusion rejected |
| assignment `*acc = 2` | state test fails | 101, invariant on first iteration | Actual semantic mutation rejected |
| bound clause only | compiles | 101, postcondition | State clause is needed to retain this result |

The rejected controls have verification diagnostics and no internal error. The
native mutant compiles and runs the same test, failing on an observed state
mismatch. The positive contract says nothing about the initial value for `n=0`;
the native test checks preservation there, but that stronger frame property is
not claimed as Prusti-proved. No finite test executes `usize::MAX` iterations;
the accepted symbolic contract has no bound precondition.

**Tested: emitted-copy diagnostic (`full-r1`).** Both copies run the original
three distinct/repeated/two-error tests with identical status and retained state.
The baseline `lib.rs` and block are byte-identical to #1790/r2. The annotated
copy's `lib.rs` is identical; erasing exactly one marked `body_invariant!(true)`
line restores the original block byte for byte. Baseline: Prusti101 internal
permission error. Annotated: Prusti101 postcondition failure on length
monotonicity, with no internal error. The inserted invariant is insufficient for
the property. This is progress in diagnosis, not a verified emitted loop.

### Run records

| Run | trs ID | Job exit | Peak GiB | CPU seconds |
| --- | --- | --- | --- | --- |
| scalar-r1 (miss) | j261222044452294-3309965-0 | 101 | 0.95 | 131 |
| explore-r2 | j261222045128649-3364915-0 | 0 | 1.07 | 134 |
| full-r1 | j261222045312412-3378038-0 | 0 | 0.66 | 103 |
| scalar-r3 | j261222050026343-3446176-0 | 0 | 0.81 | 141 |

**Measured:** counters above are trs-reported, rounded, per job. Every job
requests 2 GiB and 2 CPUs. Job exit0 means that run's stated experiment
expectations held. Exploratory and full-copy rows may contain failed Prusti
checks; their job success does not turn those checks into passes.

### Reproduce

From this worktree, compile the runner and run it under trs with fresh evidence
and scratch names. Example:

```sh
trs run --name panini1806-replay --class interactive --mem 2G --cpus 2 --timeout 20 \
  --dir "$PWD" --env SCRATCH_ROOT=/mnt/ssd/tmp/panini-1806/replay \
  -- bash -c 'mkdir -p "$SCRATCH_ROOT" && rustc --edition 2024 scripts/charon/replay_emitted/invariant1806.rs -o "$SCRATCH_ROOT/runner" && "$SCRATCH_ROOT/runner" scalar replay'
```

Use `full NEW_NAME` for the true-annotation diagnostic or `length NEW_NAME` for
entry-length experiments. Existing evidence directories are refused. The
historical exploratory runner is pinned at commit
`cd4a940` and must be read from that commit to reproduce `explore-r2`; the original
failed scalar runner is pinned at `3a7c100`. Archived sources remain usable
independently with their retained Cargo manifests. Target directories are scratch,
not committed evidence.

### Limits

**Tested:** this is a diagnostic Rust/Prusti experiment. **Lean: missing.** No Lean
proof or Rust-to-Lean source link is added; no emitted replay correctness,
termination theorem, `gen_ok`, iterator model or trusted Vec library is claimed.
The runner itself is native tooling, not Prusti-verified. The governed independent
review timed out after150s (exit124), so there is no reviewer verdict. No production
emitter/runtime, proof standard, quota, startup, approval or deployment change.

### Entry-length invariants (`length-r1`)

**Tested:** three further copies preserve the original three native tests each.
An `old(out.len())` bound at the body head and an explicit entry-length snapshot
bound at the body head both reach a postcondition failure. Moving the snapshot
bound after `out.push(value)` reaches an invariant-establishment failure in the
first iteration. All exit101 with verification errors, no internal error. There
is no length-contract pass to validate with a negation yet.

The snapshot copies add one marked `let __entry_len = out.len()` before the
included block. Erasing that line restores the original `lib.rs`; erasing the
single marked invariant restores the original included block. This distinction
matters: these are diagnostic copies with a prelude, not unchanged emitted code.
**Construal, next step:** isolate Vec push/length framing from replay runtime
calls and the early Result exit, varying one boundary at a time. The failed
invariant does not establish a defect in Vec or in the emitted replay.

**Measured:** length-r1 job `j261222050508503-3497044-0`, expectation-gate exit0,
peak0.84GiB,163CPU-seconds. The installed Prusti source commit was read as
`682edd0677366365f2ea07c1c20cd11c5762dcab`; historical pilot details are reported
in `/mnt/ssrhdd/tools/prusti/PRUSTI-PILOT.md`.

### Final acceptance replay and continuation

**Tested:** `scalar-r4` reruns the same positive and three controls after the
runner's gate was strengthened to require the intended assertion, first-iteration
state invariant and postcondition diagnostic respectively. All expectations pass;
the positive Prusti check is0, controls101, and the native assignment mutant fails
the observable-state test. **Measured:** trs `j261222051231329-3581534-0`, exit0,
peak1.00GiB,151CPU-seconds. This validates the stronger gate, not an additional
independent property. Each run retains `trs-explain.txt` and `trs.log`.

**Tested independently of the Rust materializer:** `source-audit.log` records
standard `sed` removal and `cmp` checks for all four annotated copies, five
native three-test receipts and a clean diff of production/proofs/tests/captured
source against the parent commit. `refusal-audit.log` records refusal of an
existing evidence directory, a path traversal name and an unknown stage before
new output; the saved earlier summary remains byte-identical. Rustfmt and
whitespace checks pass. `SHA256SUMS` covers the retained evidence files other
than itself.

**Open continuation: Sarasvati #1808.** Establish the smallest Vec push/length
contract, then vary borrowed loop, runtime-call framing and early Result exit
one factor at a time in a new isolated worktree. Keep existing source captures
and arithmetic checks, require semantic controls if a positive passes, and
retain precise unsupported results otherwise. #1806 closes its bounded
investigation; the emitted-source Rust/Lean contract remains open.
