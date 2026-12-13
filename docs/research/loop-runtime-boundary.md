# The runtime/model boundary

A runtime slot is reusable storage for a future. A result index identifies an
input permanently. Those are different identities: `Slot.index` connects them.
The Lean models retain result indices but have no reusable storage pool.

**Construal:** the following is a hand-read correspondence, not extracted Rust
semantics. `pollStep_sim` proves a relation between Lean models only.

| Rust operation in `src/graph_rt.rs` | Model operation | Remaining condition |
|---|---|---|
| `advance`: `index = results.len()`, `results.push(None)`, `slot.index = index` (or a new `Slot`) | `LoopSlots.Step.admit`, `LoopPoll.PollStep.admit` | Iterator consumption and reusable slot ownership must agree with the ghost count |
| `advance`: write `results[slot.index]`, clear the future, push storage index to `free` | `LoopSlots.Step.complete` | Live storage slots must carry distinct result indices and the right input |
| `advance`: enumerate physical slots, skip sleeping or empty ones | `LoopPoll.pass` uses a ready predicate over an abstract list | Physical scan order need not equal admission order; a reordering simulation is still required |
| `advance`: `running < bound`; constructor uses `bound.max(1)` | `LoopBound.BStep`, positive bound | Connect running count to live slots; tokens may restrict admission further |
| `advance`: catch a panic, stop new admission after the sweep | `LoopPanic.PStep.sweep` | Connect caught outcomes and stop flag; already started work still drains |
| `poll`: return when running is zero and iterator absent | `LoopPoll.poll_final` / `LoopPanic.poll_panic_final` | Establish final-state hypotheses for the actual runtime |

For example, suppose physical slots 0 and 1 hold inputs 0 and 1. Input 0
finishes while 1 remains pending. Input 2 reuses storage slot 0, whose
`index` becomes 2. The next physical sweep visits inputs 2 then 1, while the
abstract admission-ordered active list is [1, 2]. This is not evidence of a
wrong result: `LoopSlots.Step.complete` allows completion anywhere in its list.
It does prevent identifying the physical sweep with `LoopPoll.pass` by definition.
A suitable next proof is a simulation directly into `LoopSlots.Steps`, with a
relation from live physical slots to abstract entries that ignores their order.

Wake delivery, atomic memory ordering, token liveness, cancellation and streaming
(`poll_next_in_order` / `poll_ready_in_order`, which take results out) are outside
this completion-only mapping. Pure, total per-input outcomes remain a premise.
No termination or current Rust semantic refinement is proved here.

## Keep the hand-read inputs current

**Tested contract:** `tests/loop_runtime_drift.rs` invokes GNU `sha256sum` on
`verify/loop-runtime.sha256`. Normal `cargo test` runs it. A standalone bounded run is:

```sh
CARGO_MANIFEST_DIR="$PWD" rustc --edition=2024 --test tests/loop_runtime_drift.rs -o /tmp/loop-runtime-drift
/tmp/loop-runtime-drift
```

For a manual build outside Cargo, set `CARGO_MANIFEST_DIR` to the checkout root
on the `rustc` command. The test rejects changed runtime and model bytes and
missing files. Its fixtures change the result destination, the reused slot's
index, and the model's consumed count, and remove a model file; the unchanged
fixture must pass first. GNU `sha256sum` is an external trusted tool in this gate.

The entire files are pinned deliberately: even comment-only edits request a
review. The manifest is review data, not a semantic certificate. After any pinned
file changes, inspect the mapping and exclusions above, run the correspondence
tests and affected Lean gates, then regenerate the manifest with `sha256sum` on
its listed files. Never blindly repin to make CI green. The gate cannot detect a
mistaken review or a matching edit to the manifest.

Prusti: missing for this test harness; Lean: no theorem about this harness.
It is tested CI tooling, not a newly verified Rust deliverable. Existing Lean
proof bodies and production Rust are unchanged.
