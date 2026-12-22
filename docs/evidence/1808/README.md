# Sarasvati #1808: isolate Vec length framing

## Hear it as it is

The assigned request is “Establish smallest Vec push/length contract, then isolate
borrowed-loop, runtime-call and early-Result framing boundaries with semantic
controls in a new worktree.” Parent: `4f54baa1743e7143355c71cafaf644a85dbbdd88`.
The original emitter and captured replay must remain unchanged.

**Reported baseline:** #1806 length-r1 rejected both head postconditions and the
tail invariant. Its retained sources and logs are in `../1806/length-r1`.
Those results have not been rerun in this activity.

## Reflect

**Construal:** a failed contract in a composite replay does not identify which
boundary loses the property. Define the diagnostic first: with entry length L,
a successful push leaves length L+1, hence at least L. Check a borrowed Vec
without a loop first; add a loop, runtime calls, and an early Result return as
separate factors. Keep overflow checking on. Capacity premises, if required by
the installed standard-library specification, must be explicit and nonvacuous.
A positive result requires a rejected negation and actual observable-state
mutation at the intended obligation. No trusted replacement Vec is allowed.

## Plan and limits

1. Isolated worktree and exact parent/source audit.
2. Smallest borrowed Vec push contract or exact unsupported boundary.
3. One-factor ladder with native state cases and semantic controls if supported.
4. Independent source/receipt checks, learning, and exact continuation.

## Results

**Tested:** `boundary-r1` checks six standalone borrowed-Vec fixtures. Every
formal invocation uses `PRUSTI_CHECK_OVERFLOWS=true`, separate native/formal
targets, and the installed Prusti wrapper. The plain push has no preconditions.

```rust
#[ensures(out.len() >= old(out.len()))]
pub fn f(out: &mut Vec<u32>, value: u32) {
    out.push(value);
}
```

| Fixture | Native | Prusti | Exact observed obligation |
| --- | --- | --- | --- |
| Identity: leave borrowed Vec untouched | 9 cases pass | 0 | Length postcondition accepted |
| Identity plus negated length assertion | 9 cases pass | 101 | Asserted expression might not hold |
| Plain push, as above | 9 cases pass | 101 | Postcondition might not hold |
| Push with `out.len() < usize::MAX` premise | 9 cases pass | 101 | Postcondition might not hold |
| Push with explicit entry-length snapshot | 9 cases pass | 101 | Local monotonic-length assertion might not hold |
| Replace push with `*out = Vec::new()` | Fails, length decreased | 101 | Postcondition might not hold |

Native cases cross initial lengths 1, 0, 3 with values 0, 1, `u32::MAX`.
The nonempty reset witness starts with `[44]` and value0, then observes length0.
No fixture has a new trusted function. These tests use ordinary `alloc::vec::Vec`.
The reset is a real state mutation, but cannot validate a positive push proof:
there is no accepted positive push proof here. The negation control validates
only the accepted identity frame. Native success does not prove a symbolic bound.

**Tested:** plain-r2's proposed capacity premise is rejected as an invalid
specification: `Vec::capacity` is impure in pure code. Prusti explicitly says
contracts are skipped where that spec cannot be encoded. Those capacity-bearing
cases provide no contract evidence. The raw logs also show a verification error
for plain-r2's negated assertion; its invalid capacity premise still prevents
treating it as a valid proof control. The failed expectation gate remains101.

**Construal:** the first measured boundary is one push, before any loop, replay
runtime call, or Result exit. An untouched borrowed Vec retains the length frame;
a local snapshot does not fix the push case. This does not identify a Vec bug,
a Prusti soundness defect, the internal reason for the failure, or a stronger
failure in the full replay. The installed `alloc_spec/vec.rs` inspected in this
pass declares `len` and `as_slice`; that file alone is not a complete call-model
audit. No trusted replacement/library annotation is introduced to force a pass.

### Runs and reproduction

| Run | trs job | Job exit | Peak GiB | CPU seconds |
| --- | --- | --- | --- | --- |
| plain-r1 | j261222061100459-4143318-0 | 101 | 0.18 | 10 |
| plain-r2 | j261222062658139-92173-0 | 101 | 0.96 | 188 |
| boundary-r1 | j261222064515973-269549-0 | 0 | 1.10 | 204 |
| boundary-r2, exact diagnostic gate | j261222065433169-364886-0 | 0 | 0.96 | 273 |

**Measured:** trs counters above are rounded per-job measurements. A job exit0
means its diagnostic expectations held, not that every Prusti check passed.
The first run failed dependency resolution before verification; see [MISSED.md](MISSED.md).
The second reached checking after a bounded online index refresh, then exposed
the invalid capacity specification. `plain` remains an exploratory stage whose
capacity expectations fail; it is not an acceptance command.

Reproduce the exact-diagnostic acceptance stage with a fresh name and scratch:

```sh
trs run --name panini1808-replay --class interactive --mem 2G --cpus 2 --timeout 15 \
  --dir "$PWD" --env SCRATCH_ROOT=/mnt/ssd/tmp/panini-1808/replay \
  -- bash -c 'mkdir -p "$SCRATCH_ROOT" && rustc --edition 2024 scripts/charon/replay_emitted/vec1808.rs -o "$SCRATCH_ROOT/runner" && "$SCRATCH_ROOT/runner" boundary replay'
```

Formal Cargo resolution allows the network with a 30-second HTTP timeout and
one retry; native checks remain offline. No credentials, provider model transport,
quota settings, or compiler/library installations are changed by this experiment.
The retained final lockfiles omit formal-only dependencies visible in the compile
logs; they are not a complete frozen dependency graph. An offline replay is not
guaranteed. Exact source/result reproduction is distinguished from fully pinned
dependency reproduction.
The exact-diagnostic gate requires identity0, the intended assertion/postcondition
diagnostics, no internal/invalid-specification errors, and the native reset length
witness. Existing evidence directories and unsafe run names are refused.

### Limits and continuation

**Prusti:** identity pass; push length fail; capacity specification unsupported
(impure call). **Lean: missing.** The materializer is tested native tooling,
not Prusti-verified. There is no emitted-source refinement, `gen_ok`, termination
claim, or verified Rust+Lean deliverable. Original emitter/runtime/captured sources
are unchanged from the recorded parent. A governed independent review timed out
after150s (exit124); no reviewer verdict is claimed.

**Tested acceptance:** boundary-r2 repeats all six sources byte for byte and
passes the stronger exact-diagnostic gate. The independently written shell audit
in `source-receipt-audit.log` compares five intended source edits, both replay
summaries, native receipts, exact formal outcomes, original-source preservation,
and formatting. `refusal-audit.log` records rejection of an existing run, path
traversal, and an unknown stage before evidence writes; the saved summary is
unchanged. Audit output is not an independent model review.

**Retained limit:** the borrowed-loop/runtime-call/early-Result ladder has not
been checked: its standalone positive push prerequisite failed. Preserve that
distinction instead of attributing the full replay failure to a loop.

**Next research question (construal):** does the installed call model fail to
retain this relation for an owned Vec too, or specifically at a mutable borrower?
Sarasvati **#1813** records the comparison of identity and push with returned
owned state/local snapshots in a new isolated activity. Inspect the actual call
contract before attributing cause.
Keep all trust boundaries and original emitted source intact.
