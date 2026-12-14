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

### Order transport draft (Sarasvati #1596)

**Proved (Lean v4.22, trs j261214012425662-2257573-0 exit 0):**
`verify/LoopSlotOrder.lean` defines
`Rel`: result vectors are equal and active lists are permutations of entire
`(result index, input)` pairs. `step_transport` replays a step
from a related state with an existential related endpoint; `steps_transport`
extends this to finite runs. `sweep_transport` applies it to `LoopPoll.pass`
in an arbitrary physical order. This does not assert equality of the surviving
active lists or equate the two ready-predicate evaluations.

Preserving just the sets of indices and inputs separately would lose their
association: `unpaired_mutant` gives two states whose index lists and input
lists are each permutations, yet a completion in one has no counterpart with the
same result vector in the other. `storage_index_mutant` distinguishes writing result 2
from writing storage slot 0 after reuse. Axioms: the three transport lemmas and
`step_results` use only `propext`; `unpaired_mutant` uses
`propext, Classical.choice, Quot.sound`; `storage_index_mutant` uses none.
`check-1596.sh` rejects any other axiom, including `sorryAx`.

Even after these lemmas pass, Rust must establish unique live result indices,
correct inputs and iterator consumption, physical readiness decisions, and
storage allocation/reuse. Running counts, panic handling and final-state
conditions remain separate obligations. A transported abstract run alone is
not evidence that the physical runtime executes that run.

### The storage pool (Sarasvati #1619)

**Proved (Lean v4.22, trs j261214013551477-2332085-0, `GATE1619_PASS`):**
`verify/LoopSlotPool.lean` models storage as `slots : List (Option (Nat × X))`
(`none` is a cleared future, `some (j, x)` is result index `j` with input `x`)
and a `free` stack. `PStep` has three cases, as in `advance`: `reuse` pops
storage slot `s` and writes result index `results.len()` into it, `fresh` pushes a slot,
and `complete` writes `results[j]`, clears slot `s` and pushes `s` to `free`.
The abstraction keeps live slots in physical order. Under `FreeOk` (the free
stack has no duplicates, and each entry names a cleared slot), `pstep_sim`
shows that every pool step preserves `FreeOk` and is a `LoopSlots.Step` up to `Rel`.
`psteps_sim` extends this to finite runs through `step_transport`. For example,
reusing storage slot 0 for input 2 appends `(2, x)` to the abstract list even
though it sits first physically. `live_reuse_mutant` pops a free entry that
names a live slot: input 0's entry is overwritten, and no abstract step relates.
Axioms: `fill_perm` uses `propext`; the others use `propext, Quot.sound`.

This closes the storage allocation/reuse obligation for the model only. Rust must
still establish `FreeOk` (the code pushes `s` exactly when it clears that slot's future),
and readiness, tokens, wakes and panics are not modelled in `PStep`.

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
index, the model's consumed count and the pool model's free-stack push
(`verify/LoopSlotPool.lean`, pinned since #1627), and remove a model file; the unchanged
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
