# The runtime/model boundary

A runtime slot is reusable storage for a future. A result index identifies an
input permanently. Those are different identities: `Slot.index` connects them.
The slot models retain result indices; the later pool model below also represents
reusable physical storage. These remain hand-written models.

**Construal:** the following is a hand-read correspondence, not extracted Rust
semantics. `pollStep_sim` proves a relation between Lean models only.

| Rust operation in `src/graph_rt.rs` | Model operation | Remaining condition |
|---|---|---|
| `advance`: `index = results.len()`, `results.push(None)`, `slot.index = index` (or a new `Slot`) | `LoopSlots.Step.admit`, `LoopPoll.PollStep.admit` | Iterator consumption and reusable slot ownership must agree with the ghost count |
| `advance`: write `results[slot.index]`, clear the future, push storage index to `free` | `LoopSlots.Step.complete` | Live storage slots must carry distinct result indices and the right input |
| `advance`: enumerate physical slots, skip sleeping or empty ones | `LoopPoll.pass` uses a ready predicate over an abstract list | Connect the actual physical sweep to the existing order transport and pool sweep models |
| `advance`: `running < bound`; constructor uses `bound.max(1)` | `LoopBound.BStep`, positive bound | Connect running count to live slots; tokens may restrict admission further |
| `advance`: catch a panic, stop new admission after the sweep | `LoopPanic.PStep.sweep` | Connect caught outcomes and stop flag; already started work still drains |
| `poll`: return when running is zero and iterator absent | `LoopPoll.poll_final` / `LoopPanic.poll_panic_final` | Establish final-state hypotheses for the actual runtime |

For example, suppose physical slots 0 and 1 hold inputs 0 and 1. Input 0
finishes while 1 remains pending. Input 2 reuses storage slot 0, whose
`index` becomes 2. The next physical sweep visits inputs 2 then 1, while the
abstract admission-ordered active list is [1, 2]. This is not evidence of a
wrong result: `LoopSlots.Step.complete` allows completion anywhere in its list.
It does prevent identifying the physical sweep with `LoopPoll.pass` by definition.
The order and pool simulations below relate the hand models to `LoopSlots.Steps`
while ignoring active-list order. Connecting actual Rust to these models remains open.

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
(`verify/LoopSlotPool.lean`, pinned since #1627; `verify/LoopSlotOrder.lean`
is pinned since #1924), and remove a model file; the unchanged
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

## Emitted Rust boundary (Sarasvati #1701, 2026-12-15)

**Measured baseline:** inspected candidate
`96a297c3addb31676c144425b0d2153b2dab30f5`, not GitHub main. The emitter is now
[loops/mod.rs](../../psync-graph/src/loops/mod.rs); older notes naming
`psync-graph/src/loops.rs` describe an earlier layout. The inherited correspondence
results above are historical evidence, not new runs at this candidate.

**Construal, source correspondence:** for an ordinary non-streamed, non-parallel
prefetch, the boundary has four separate pieces:

| Source at that candidate | What must be connected |
|---|---|
| Rewriter::prefetch, loops/mod.rs:214–224 and 329–400 | chain_code_with returns the same item's exit slots and live bindings that binding_pattern later unpacks; reraise precedes unwrap and every rest statement |
| Rewriter::prefetch, loops/mod.rs:357–362 and 413–422 | futures are created in input order, the whole bounded join finishes, then its vector is replayed in input order; this is all-prefixes-first, not depth one |
| JoinAllBounded::advance and poll, graph_rt.rs:469–570 | a completion writes its carried result index, not reusable storage position; normal final results are collected in index order |
| ChainCode::binding_pattern and chain_code_with, schedule.rs:409–447; Slots::reraise, exits.rs:46 | the tuple decoder preserves binding identity and the original residual behavior, including which source exit resumes |

The exact Rust files are linked below; line ranges here identify the inspected
baseline and are not stable API references:
[emitter](../../psync-graph/src/loops/mod.rs),
[chain builder](../../psync-graph/src/schedule.rs),
[exit builder](../../psync-graph/src/exits.rs),
[runtime](../../src/graph_rt.rs).

**Proved in models, reported:** `final_mapM` (LoopSlots.lean:211) handles
input-ordered error replay. `poll_init` (LoopReplay.lean:75) derives freshness
under its snapshot, independence and Overlay premises. The pool's
`run_sim` (LoopSlotPool.lean:136) starts from its empty model pool, so it is
no longer necessary to leave FreeOk as an initial assumption for that theorem.
None of these statements extracts Rust. `LoopLane.lean` still gives the lane
reflexive gen_ok fields with implementation equal to model.

### Smallest source-bound obligation

**Construal, proposed checkable definition:** first restrict to a single prefix
returning Result and a synchronous rest, finite input, no panic, no iterator side
effects, no streaming, fission, parallel rests or fallback. Given a vector of
normally completed outcomes in input order, translate the *actual emitted replay
block* and its residual/binding decoder. For every such vector, its decoded
return value and carried state must equal the sequential fold of the same rest,
stopping at the first input-order Err before that item's rest. The prefix result
and its carried item must stay paired, even when values repeat. This is a
conditional replay theorem, not whole-loop gen_ok: it assumes the vector's
provenance and needs an explicit state/tuple decoder.

The minimal translation should consume expansion produced by the real emitter,
rather than a second handwritten Rust replay helper. Attempt the synchronous
subset through the existing [Charon path](../../scripts/charon/llbc2lean.py),
record unsupported constructs, and put the source/expansion digest and decoder
beside the generated semantics. Acceptance requires a Lean replay theorem with
only the allowed axioms and the corresponding Rust Prusti contract with overflow
checks and a failing negation probe. Neither translation nor these new proofs
has run in #1701. Do not replace an unsupported construct with a trusted claim.

After that, separately establish that real advance/poll transitions refine the
pool model, that final-state hypotheses hold, and that prefix closures implement
the declared operations and footprint premises. The synchronous replay theorem
alone cannot establish those facts or termination. Duplicate-target fallback
and bound normalization to at least one need their own cases. BRIEF's adjacent
premise belongs to the depth-one model, not this all-prefixes-first emitter.

### Freshness and falsification

**Tested-tool contract:** the manifest now also pins the emitter, chain builder
and exit builder, with drift controls for reversed replay, deleted residual
replay and renamed decoder builders. These are byte-drift tests; the rename
controls are not compiled semantic mutants. Existing runtime/model controls
remain. No production Rust or proof body changes.

The existing [correspondence tests](../../tests/loop_correspondence.rs) are the
smallest executable witness: three distinct inputs under bound two force slot
refill and out-of-order completion; two different errors distinguish input order
from completion order. Empty, singleton and duplicate inputs are controls. A
reversed vector is the semantic falsifier reported in the older correspondence
note; new drift checks must not be reported as a rerun of that semantic mutant.
Prusti: missing for the changed test harness; Lean: no new theorem about it.
A passing test is tested tooling, not a verified Rust/Lean translation.


### Acceptance for this bounded map

**Tested (2026-12-15):** candidate
`d3b79634450eb8d2455d1e5b5f500aa6f488202b`, trs
`j261215180611947-2109876-0`, terminal exit 0 and C1701_PASS.
The command was:

```sh
cargo test --no-default-features --features std \
  --test loop_runtime_drift --test loop_correspondence --test graph
rustfmt --edition 2024 --check tests/loop_runtime_drift.rs
bash scripts/check-doc-lean-cites.sh docs/research/loop-runtime-boundary.md
git diff --check
```

All 43 tests passed: 38 graph regressions, two actual macro/runtime witnesses,
and three drift/coverage tests. The drift fixture first accepts unchanged bytes,
then rejects eight changed-source cases and a missing model file. Twelve input
hashes match. The citation gate resolved three theorem citations. The receipt is
[gate.log](../evidence/1701/gate.log), with
[resource/terminal record](../evidence/1701/terminal.txt).
**Measured:** peak memory 0.73 GiB, 82 CPU-seconds; this is a run cost, not a
productivity or optimality result. The governed consult timed out (124) during
startup with no findings; independent review remains unclaimed.

These are acceptance checks for the map and freshness tooling only. No new
Lean or Prusti run occurred, and emitted-Rust gen_ok remains open. Later edits
in this activity change this documentation and learning/receipt files only;
source, tests and pinned inputs retain the tested candidate's bytes.

## The emitted single-prefix replay (Sarasvati #1737, 2026-12-15)

**Tested:** the replay loop that `psync-expand` prints for `tests/loop_correspondence.rs::emitted`
is sliced verbatim, with one path rewrite, into
[scripts/charon/replay_emitted](../../scripts/charon/replay_emitted/FINDINGS.md). There it satisfies
`replay(map enc os, out) == sequential(os, out)` on the named distinct, repeated and two-error cases, and on 682
exhaustive small cases. An exit-drop mutant fails. The decoder `enc` is hand-read (**construal**).
**Measured:** Charon 0.1.341 translates the block (rc 0). The existing `llbc2lean` path cannot read
0.1.341 names, and its integer-footprint fragment lacks Vec, Option, `?` and trait dispatch, so no Lean
replay theorem exists yet. Prusti is not installed. No gen_ok and no emitter change.

### Source decoder and state observation (#1737 slot2, 2026-12-17)

**Tested:** `tests/loop_replay_source.rs` regenerates the captured function with
the actual emitter and checks both experiment slices against its published
syntax. `replay_emitted::emitted_prefix` executes the actual prefix closure with
a ready supplied read outcome, and `replay_state` retains carried state on Err.
The observer is now `(Result<(), error>, carried Vec)`: Result<Vec,error> alone
hides state changes on error paths. The 1,023 finite cases and named first-error
state witness pass in trs j261218042521870-3897712-0. See the
[bounded experiment findings](../../scripts/charon/replay_emitted/FINDINGS.md#state-visible-boundary-slot2-continuation-2026-12-17).
These checks do not extract a value semantics, prove the read implementation,
or establish generated-Rust gen_ok. Prusti and Lean refinement remain open.

**Tested:** six compiling semantic controls now reject state writes/clears on
error, reversed replay, missing rest and wrong prefix error/value. Four pass the
old return-only tests. Fresh checks also compare the copied Branch/Rethrow
methods with runtime source. **Measured:** current Prusti raw and sync-only
probes exit101; isolating the synchronous source leaves a mutable-Vec loop
permission diagnostic. See the findings for exact commands and receipts.
`prusti: unsupported (unchanged Vec loop permission invariant); lean: missing`
for this source refinement. Semantic postconditions, negation probes and strict
Lean acceptance remain requirements. No emitter or runtime implementation changed.
