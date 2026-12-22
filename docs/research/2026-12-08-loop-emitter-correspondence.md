# From emitted loops to the prefetch model

This trace concerns Panini's worktree at baseline `dea7589`, not a newly fetched
compiler revision. It identifies a finite executable witness and the remaining
proof boundary. It does not close `gen_ok` or P5 for loops.

## Status at `9daaf03` (2026-12-12)

The sections below record the state at `dea7589`. Since then, the
"next proof-sized obligation" has been proved, but only for the hand model.
The link to the Rust code is still open.

**Proved (Lean, `lake build PsyncVerify`, model only).** All of these are about
hand-written models: a pure, total prefix `p i` and a rest `r i` over psync `Op`s.
- *Semantics.* `Psync.prefetch_correct` (Loops.lean): running every prefix,
  then the rests in input order, equals the sequential loop when no rest writes
  what a later prefix reads. `prefetch_needs_independence` is the mutant.
- *Lane.* `PsyncLoop.loop_prefetch_correct` and `op_prefetch_correct`
  (LoopLane.lean) are `family_inv` with the invariant "prefetched value = the
  state's value at use". `prefetched_init` derives `Init` from the prefix level,
  and `lane_needs_indep` is the mutant.
- *Runtime model.* `LoopSlots.run_final` and `final_mapM` cover the slots.
  `LoopPoll.pass_steps` and `poll_final` show that the poll loop body is a run of
  `Steps`, with a ghost counter for `iter.next()`. `LoopPanic` covers R3, and
  `LoopBridge.join_prefetch_correct` shows the completion trace is a permutation
  that `LoopPerm.prefetch_correct_perm` accepts.
- *Guard.* `guard_exits_commit` (LoopGuard.lean): a prefetch commits only when a
  silent guard replay agrees.

**Tested.** `tests/loop_correspondence.rs` runs the real `#[graph]` expansion
(the 40/40 runs and the reversed-vector mutant are below). Axiom lists for the
LoopLane and Loops theorems were printed by the #1172 gate
(`/mnt/ssrhdd/handoff/panini/c1172/check.log`, build log ends "Build completed
successfully", 2026-12-12T11:21Z).

**Open: `gen_ok` / P5 for loops.** No checked fact links any of the above to the
emitted Rust code:
1. Both LoopLane instances set `impl := model`, so `gen_ok` is `rfl`. That
   proves nothing about the emitted code.
2. `LoopSlots`/`LoopPoll`/`LoopPanic` were written by hand from
   `src/graph_rt.rs`. The match with `JoinAllBounded::poll` is a **construal**
   (the map lives in `panini_401_joinall_poll_map.md`), not a translation.
3. The binding/chain match between `Rewriter::prefetch` output and
   `chains p n` / `upTo r n` is checked only by the finite tests.

**Next checked link.** First, close the gap inside Lean: prove `opLane`'s `Init`
(`b j = f j s` for every item) from `LoopPoll.poll_final`'s result vector,
instead of from the abstract prefix level. After that step, open item 1 reduces
to item 2: only the hand model of `poll` stands between the lane theorem and the
runtime. The step after that is a mechanical translation of the synchronous
replay (`for` over the slot vector, rethrow the first `Err`) through the
existing Charon path (`scripts/charon/llbc2lean.py`, as in CharonDrain.lean).
Whether that path handles the `async` `poll` itself has **not been checked**.

**Proved (#1212).** `verify/LoopReplay.lean`: `poll_init` derives `Fresh c 0` from `LoopPoll.poll_final`'s slots (prefix `j` run on snapshot `s0`) replayed in index order (`Overlay`), via `replay_eq` (replay = `runAll (upTo p n) s0` under pairwise independence). Mutant `replay_needs_indep` proves the replay differs without independence. Gate `/mnt/ssrhdd/handoff/panini/c1212/run.sh` C1212_PASS (trs j261212134323362-420499-0), axioms [propext, Classical.choice, Quot.sound]. Open: replay is a relation, not translated from Rust. In lakefile roots and `All.lean` (check-all.sh).

**BRIEF items to theorems (#1205).** Every name below was checked with rg in `verify/` at `1c2e4d1`.

| BRIEF item | Theorem | File |
|---|---|---|
| Fold; `read (i+1)` issued before `body i` | `prefetch_seq` | Loops.lean |
| Disjoint writes/reads imply equal folds | `prefetch_correct` | Loops.lean |
| Mutant: body writes what the next iteration reads | `prefetch_needs_independence` | Loops.lean |
| Invariant as `step_ok` of a Lane | `loop_prefetch_correct`, `op_prefetch_correct`, `prefetched_init` | LoopLane.lean |
| Lane mutant | `lane_needs_indep` | LoopLane.lean |
| Prefetch as speculation, kept only if a guard agrees | `guarded_prefetch_correct`, `guard_agrees`, `guard_fires_on_mutant` | LoopGuard.lean |
| Guard as an Exits.lean exit | `guard_exits_commit`, `guard_prefetch_end_to_end` | LoopGuard.lean |
| Family instance | `family`, `family_inv` | Family.lean |

Open: `gen_ok`/P5 (above). The guard is also a model: a real guard recomputes
`f i s`, which costs the read that the prefetch saved (LoopGuard.lean header).

A prefix produces an item-local value; a rest consumes that value and changes
the carried state. The source alternates prefix and rest. The emitted loop
completes a bounded level of prefixes before replaying rests in input order.
Completion order and replay order are different things.

## Source correspondence

- `psync-graph/src/loops.rs`, `Rewriter::prefetch` (around lines 440–544):
  `chain_code` packages each item's prefix bindings; futures are collected in
  input order, awaited with `join_all_bounded_caught`, and replayed by a `for`
  over the returned vector. Slot residuals are rethrown before rest statements.
  The runtime target check may instead select the original source loop.
- `src/graph_rt.rs`, `JoinAllBounded::poll` (around lines 323–380): an input
  index is allocated at admission; completion writes `results[index]`, and the
  final vector is collected in index order. A freed slot admits the next item.
  Thus completing item 1 before item 0 must not feed item 1 to rest 0.
- `verify/Loops.lean`: `chains p n` and `InterleaveAll` describe the prefix
  level; `upTo r n` describes input-ordered rests. `prefetch_correct` proves
  equivalence given prefix independence and rest/later-prefix independence.
  `prefetch_exits` additionally models recorded outcomes and dead speculative
  outputs. Instrumentation is excluded from semantic equality.
- `verify/LoopLane.lean`: `Prefetched`, `Fresh` and `prefetched_init` establish
  the invariant needed at use. Both lane instances still set `impl := model`;
  their reflexive `gen_ok` fields do not establish a fact about emitted Rust.

## Smallest useful executable witness

`tests/loop_correspondence.rs` uses the actual `#[graph]` expansion and executor.
Three inputs under bound 2 exercise initial overlap and slot refill. The source
and generated versions must return the same values, including duplicates, after
prefixes complete out of order. Empty and singleton inputs cover boundaries.
A second case has two distinct errors: the later input fails first in wall-clock
order, but the earlier input's error must be rethrown. The observed completion
trace makes fallback to the source loop detectable.

The helper is declared read-only except for explicitly observed trace state.
The trace is evidence of scheduling, not part of the state equivalence claim.
These finite tests exercise binding identity, ordering and residual replay; they
do not verify arbitrary Rust, effect inference, panic/cancellation, fission,
iterator effects, or all interleavings.

## Model lemma

[`LoopSlots.lean`](../../verify/LoopSlots.lean) formalizes the indexed-slot
bookkeeping as a hand-written model. `LoopSlots.run_final` proves that any
normally terminating modeled run returns the inputs mapped in input order,
regardless of completion order. `LoopSlots.final_mapM` then shows that ordered
replay agrees with sequential replay, including the earliest input-order error.
The model is included in the default `PsyncVerify` build.

This establishes the model half of the obligation below. Prefixes are pure,
total functions; panics, token accounting and wakers are outside its scope.
There is no checked translation from `JoinAllBounded::poll` to these transitions,
and no emitter binding correspondence: `gen_ok`/P5 remains OPEN.

## Next proof-sized obligation (as of `dea7589`; proved in the model since then, see Status)

For a finite input list and total, normally completing prefix futures, show the
runtime's result slot at input index `i` contains the result of prefix `i`,
regardless of completion permutation. A suitable invariant partitions admitted
indices into active and completed slots, with each index allocated once and
each completion filling only its own slot. Preserve this invariant across
admission, pending polls and completion; at normal termination all input indices
are completed. Then connect replay of those slots to `upTo r n`.

This is a proposed runtime refinement obligation, not another assumption to hide
inside `gen_ok`. It needs a semantics tied to `JoinAllBounded::poll` (or a checked
translation), plus a binding/chain correspondence for the emitter. An independent
model of indexed slots alone would still leave that translation boundary open.
Panic stops admission and requires a separate started-prefix subset argument;
do not apply the all-prefixes normal-termination statement to that case.

A mutation check on an isolated copy (`git archive dea7589`, not this
worktree) reversed the runtime's final result vector in `JoinAllBounded::poll`
(`results.into_iter().rev()`). Both tests fail on that mutant: the success case
returns `Ok([6, 2, 8])` instead of `Ok([8, 2, 6])`, and the error case returns
`Err(92)` instead of `Err(91)`. Coordinate any compiler/runtime changes with
Vyasa; this work changes neither.

## Verification

The first targeted run passed 2/2 tests under trs job
`j261209003200729-1595709-0` (peak 0.57 GiB). The formatted tests and all 38
existing graph tests passed under `j261209003514867-1625613-0` (peak 0.19 GiB).
Review then strengthened the success witness to use three distinct values
(a reversed vector must differ), keeping duplicate values as a separate case.
See the lane checkpoint for the final run on that exact revision.
The strengthened tests plus the 38 graph tests passed (40/40) under
`j261209003922566-1643253-0`. The reversed-order mutant failed both new tests
(exit 101) under `j261209005414301-1742248-0`.

With `LoopSlots` included as a root, the complete `lake build PsyncVerify` target
passed under trs job `j261209055834763-3482639-0` (3 GiB, 2 CPUs, exit 0).
