# Loops: what psync proves about a prefetched `for` loop

*A reader's guide to `verify/Loops.lean` … `verify/LoopImpure.lean` (P3). Read it top to bottom:
each section uses only the ones before it. Every name below is a declaration in `verify/`; the
file is given the first time a name appears. Companion: `2026-12-08-loop-emitter-correspondence.md`
(what the emitted Rust does, line by line).*

## 1. The problem in one example

A loop over `n` items. Item `i` first *awaits* something (a read, a request: its **prefix**
`p i`) and then *uses* the answer (its **rest** `r i`). Written plainly, the program waits `n`
times in a row:

```text
p 0, r 0, p 1, r 1, …, p (n-1), r (n-1)          -- seqLoop p r n   (Loops.lean)
```

`#[psync::graph]` rewrites it so the waits overlap: all prefixes first, at most `bound` at a time
(`join_all_bounded`), then the rests in item order:

```text
(some interleaving of p 0 … p (n-1)) ++ r 0, …, r (n-1)
```

The question the proofs answer: **when does the rewrite end in the same state as the loop as
written?** The answer is: when no rest writes what a *later* prefix reads. Everything below makes
that sentence precise, proves it, shows it is needed, and then removes it with a guard.

## 2. The vocabulary

| Word | Meaning | Lean |
|---|---|---|
| operation | reads `R`, writes `W`, has `run : State → State` | `Op Loc Val` |
| independent | neither writes what the other reads or writes, so they commute | `Independent a b` |
| the first `n` | `[f 0, …, f (n-1)]` | `upTo f n` (Loops.lean:45) |
| the loop as written | `p 0, r 0, …` | `seqLoop p r n` (Loops.lean:40) |
| a level of chains | `[[p 0], …, [p (n-1)]]` | `chains p n` (Loops.lean:50) |
| an allowed run of a level | any interleaving of the chains | `InterleaveAll (chains p n) m` |

The bound does not appear in the reordering theorem L1: that theorem covers every allowed
interleaving. `LoopBound.lean` separately models admission: `bsteps_bound` proves at most `b`
items are active, and `bounded_run_exists` gives a finished run for `b ≥ 1`. With `b = 0`,
`bound_zero_no_finish` rules out finishing a nonempty input list. These are hand-model results.

## 3. The smallest case, then all `n`

* `prefetch_two`: two items. If `r 0` is independent of `p 1`, then `p 0, p 1, r 0, r 1` equals
  `p 0, r 0, p 1, r 1`. One swap.
* `prefetch_seq`: every `n`, prefixes *in order*. Induction on `n`; the step moves `p n` left past
  all of `r 0 … r (n-1)` (`commute_list`), which is legal because each `r i` with `i < n` is
  independent of `p n`.
* `prefetch_correct` (**L1**): every interleaving the bounded join allows. Extra hypothesis: the
  prefixes are pairwise independent, so any interleaving of them equals the in-order one.

Hypotheses of L1, in words: (a) prefixes don't conflict with each other; (b) no rest conflicts
with a later prefix. Nothing is assumed about a rest and an *earlier* prefix — that order is the
same in both programs.

## 4. The hypothesis is needed: the mutant

A proof whose hypothesis is never false proves nothing. `prefetch_needs_independence` builds the
loop that breaks (b): `r 0 = bump 0` (adds to the running total at location 0) and
`p 1 = copy 0 2` (reads the total). Prefetching makes `p 1` read the total *before* `r 0` bumps
it, and the final states differ at location 2. So (b) is exactly the line between correct and
incorrect, not a convenience.

## 5. Any completion order: `LoopPerm.lean`

`join_all_bounded` may finish prefixes in any order. `interleaveAll_of_perm` shows any permutation
of the prefixes is an interleaving of single-element chains, so `prefetch_correct_perm` covers
every completion order. `witness_indep`, `witness_nontrivial` and `witness_prefetch_correct` (with
`wPre`/`wRest`) are a concrete loop on which the hypotheses hold and are not vacuous.

The slot bookkeeping of the real `join_all_bounded` (results land in the right slot whatever the
completion order) is `LoopSlots.lean` (`final_eq_map`, `run_final`, `final_mapM`), tied to the
trace order by `LoopBridge.lean` (`trace_perm_range`, `join_prefetch_correct`).

## 6. The same fact as a family member: `LoopLane.lean`

The family (`Family.lean`) asks every rewrite for a `LaneInv`: a spec step, a model step, an
invariant, and `step_ok` (under the invariant, model step = spec step). For loops:

* **steps are iterations**; the world is `(state, prefetch buffer b)`;
* `specStep`: iteration `i` computes `f i s` now; `modelStep`: it uses the prefetched `b i`;
* the invariant `Prefetched`/`Inv`: **the prefetched value equals the state's value at use**, for
  every item not yet used. This is the BRIEF's invariant, verbatim.

`loop_prefetch_correct` is then just `family_inv` for this lane. `opLane` and
`op_prefetch_correct` do the same over psync's own `Op`s, with `Init` *proved* from the prefix
level (`prefetched_init`) instead of assumed. `lane_needs_indep` is §4's mutant at this level.

Honest gap: `gen_ok` (the emitted Rust runs `modelStep`) is **OPEN** — P5 for loops. Here
`impl := model`.

## 7. Removing the hypothesis: the prefetch as a speculation (`LoopGuard.lean`)

Question from the BRIEF: is a prefetch a speculation, discarded unless a guard agrees? Yes:

* `guard_eq_spec`: if at use a guard recomputes the prefix and keeps `b i` only when it agrees,
  the guarded step *is* the spec step, for every loop and every buffer. No hypothesis (b) at all.
* `guard_agrees`: on loops the macro accepts, the guard never fires — it costs a check, never a
  re-read. `guard_fires_on_mutant`/`mutant_fires`: on §4's mutant it fires, at item 1.
* `guard_silent_model` (the Exits.lean pattern): run the *unguarded* rewrite, record whether the
  guard would fire at each item; if none fires, the run equals the spec's.
* `guardX`, `guardX_silent_correct`, `fresh_silent` (#314): the guard as a literal `XOp.exit` over
  `OpCfg`, i.e. the disagreement is an exit in Exits.lean's own sense.

Caveat in the file header: a real guard must recompute, which costs the read the prefetch hides.
It pays only when comparison is cheaper (a version number, a footprint check); §7a proves both.

**Status 2026-12-09:** `run_opModel`, `guard_prefetch_end_to_end`, `wCfg`, `wCfg_end_to_end`,
`wCfg_two_example` (LoopGuard.lean:297–358, commits de43cfb/bd37116 on
`claude/psync-p3-loops-2`) are **unbuilt**; board #316 waits on their build and a scope review.

### 7a. A cheap guard: compare a stamp, not the value (`LoopVersion.lean`, `LoopCounter.lean`)

The §7 guard recomputes the prefix, so it pays for the read the prefetch hid. A cheaper guard
compares a **stamp**: a small value recorded with the prefetch and checked at use.

**Definition.** A prefetch for item `i` is a pair `(value, stamp)`. At use, the guard keeps
`value` if the stamp is unchanged, and otherwise discards it and reads again.

There are two ways to choose the stamp. They differ in what the emitter must prove.

1. **A stamp of the state, `σ s`** (`LoopVersion.lean`). For example, a footprint hash.
   * `Covers σ f`: equal stamps ⇒ equal prefixes. The stamp must see every location a prefix reads.
   * `honest_of_prefetch`: a buffer prefetched at one state is `Honest` when `Covers` holds.
   * `stamp_prefetch_correct`: from an honest buffer, the stamp-guarded loop = the loop as written.
     There is no independence premise (b).
   * Mutant `blind_stamp_breaks`: a stamp blind to the location the prefix reads keeps a stale
     value. `covering_stamp_ok` runs the same loop with a covering stamp, and it agrees.

   `Covers` is a read-set analysis, so it is no cheaper to establish than (b).

2. **A write counter `v`** (`LoopCounter.lean`). This is the stamp a seqlock uses. Every step
   reports `dirty`, and dirty steps bump `v`.
   * `Clean g d`: a step reported clean writes nothing. This obligation is local to each write
     site, and it never mentions what a prefix reads.
   * `CInv`: every buffered stamp is `≤ v`, and a stamp equal to `v` holds the prefix's value now.
     A buffer prefetched at the start satisfies it (`prefetch_inv`).
   * `counter_prefetch_correct`: `Clean ∧ CInv` ⇒ the counter-guarded run's state = the loop as
     written. There is no `Covers` and no (b).
   * Mutant `never_bump_breaks`: a counter that is never bumped (so `Clean` fails) keeps item 0's
     stale prefetch for item 1, giving 1 where the spec gives 2. `always_bump_ok`: bumping on
     every step agrees.

**Example.** Take §4's mutant, where every item reads `s true` and writes `s true + 1`. Both items
are prefetched at counter 0. Item 0 writes, so it is dirty and `v` becomes 1. At item 1 the
stamp 0 ≠ 1, so the guard re-reads and gets 1. The result is 2, the spec's answer.

**Limits.** Precision depends on `dirty`: one dirty step invalidates every outstanding prefetch.
A counter that is always bumped is correct, but every prefetch after the first write is then
wasted. Both files are models. That the emitted Rust bumps the counter at every write site
(`Clean`) is part of P5 (`gen_ok`), which is OPEN.

### 7b. Discarding a fired item: `LoopRecover.lean`, `LoopBuffer.lean`

§7 decides *whether* item `a`'s prefetch is stale: `guardX` exits with `some a`. This section
says what happens to the work already done at and past `a`.

**Recover.** `recover c a m s` runs items `a, …, a+m-1`. A silent exit keeps the guarded step. A
fired exit throws away item `a`'s speculative output and runs `r a ∘ p a` (the item as written)
on the state *before* `a`. `recover_correct`: `recover c 0 k s = run (opSpec c) k s` for every
`k ≤ c.n` and every `s`, with no freshness or independence premise. Mutant `keep_breaks` (`wCfg 1`,
input 5, slot 0): keeping the speculative output leaves the accumulator at 0; recovery gives 5.

**Buffer.** Re-running on the state before `a` needs that state. A write-through runtime has
overwritten it and would have to save it first. `LoopBuffer` writes into a buffer instead:
`b : Loc → Option Val`, read through as `view b s`. The base `s` stays untouched until the exit is
known. One lemma does the work, `view_bufRun`: committing a buffered run is the run. The buffer
has an entry exactly on the item's write set (`bufRun_support`). Mutants: `through_breaks` (write
through, then re-run: 8, not 5) and `underbuffer_breaks` (drop a write-only location: 0, not 7).

**Pipelined layers.** The rewrite starts item `a+1` before item `a` commits, so each item
speculates into its own layer, reading through the layers below it (`specLayers`). `scan`
commits the layers in order and decides item `a`'s exit on the *committed* state:

* silent: commit layer `a`, go on;
* fired: drop layers `≥ a`, run `r a ∘ p a` on the committed state, re-speculate `a+1, …` from
  the result.

*Invariant.* When `scan` reaches item `a`, the committed state is `recover`'s state at `a`, and
every remaining layer was speculated over exactly that history. `pipe_eq_recover` proves
`pipe c a m s = recover c a m s` by induction on `m`; the silent case is `view_bufRun`. With
`recover_correct` this gives `pipe_correct`: `pipe c 0 k s = run (opSpec c) k s` for `k ≤ c.n`
and every `s`.

*Why the later layers must go.* Layer `a+1` was speculated over layer `a`. A fired exit at `a`
means layer `a` read a stale value, so everything above it did too. `keep_layers_breaks` (mutant
`scanKeep`: recover `a`, keep the later layers) shows this on `wCfg 2`. Location 0 is the
accumulator; item `i` copies input `3i+1` into slot `3i+2` and adds the slot to 0. The start
state has input 0 = 5 (location 1) but slot 0 = 3 (location 2), so slot 0 is stale; input 1
and slot 1 (locations 4, 5) are both 1, so slot 1 is fresh.

| step | correct `pipe` | mutant `scanKeep` |
|---|---|---|
| speculate | layer 0: `acc ↦ 0+3 = 3`; layer 1 over it: `acc ↦ 3+1 = 4` | same |
| item 0 | exit fires (slot 0 ≠ input 0); recover: slot 0 := 5, `acc = 0+5 = 5` | same |
| after item 0 | re-speculate layer 1 over `acc = 5`: `acc ↦ 6` | keep old layer 1: `acc ↦ 4` |
| item 1 | silent (slot 1 = input 1); commit | silent; commit |
| result `acc` | **6** = 5 + 1, the loop as written | **4** |

The theorem states both numbers (`pipe … 0 = 6 ∧ scanKeep … 0 = 4`); its proof gets the 6
through `pipe_correct`. The middle rows are a hand trace of the definitions, consistent with
those two values.

*A bounded window.* `pipe` speculates all `m` items before scanning. `pipeW c w a m s` keeps at
most `w+1` layers in flight: it pipes `min (w+1) m` items from the committed state, then repeats
from the result. Recovery is a fold over the items, so it splits at any point:
`recover_add`: `recover a (k+m) s = recover (a+k) m (recover a k s)`. Strong induction on the
items left, with `pipe_eq_recover` for each window, gives `pipeW_eq_recover`, and hence
`pipeW_correct`: `pipeW c w 0 k s = run (opSpec c) k s` for `k ≤ c.n`, every `w` and every `s`.

The window must start from the *committed* state. The mutant `pipeWStale` speculates every window
from the loop's start state `s0`. On `keep_layers_breaks`'s state with `w = 0` (one layer per
window), `stale_window_breaks` states the loop's 6 against the mutant's 1:

| window | correct `pipeW` | mutant `pipeWStale` |
|---|---|---|
| 1: item 0 | fires; recover: slot 0 := 5, `acc = 5` | same |
| 2: speculate item 1 | over the committed `acc = 5`: `acc ↦ 6` | over `s0`'s `acc = 0`: `acc ↦ 1` |
| item 1 | silent (slot 1 = input 1); commit | silent; commit |
| result `acc` | **6** | **1** |

The proof gets 6 through `pipeW_correct`; the middle rows are a hand trace consistent with both
values.

**Boundaries.** What these files do *not* say:

* `pipe_eq_recover` is about the layers `specLayers` builds, not `scan` over an arbitrary list
  of buffers. `scanKeep` runs on such a list (stale layers after a fire), and it fails.
* `recover_correct` and `pipe_correct` assume `k ≤ c.n`, and they need it. `recover` re-runs
  `p a` and `r a` at every `a`, while `opSpec` is the identity past `c.n`. `recover_needs_bound`
  (`wCfg 0`, input 5) gives 5 after one step of `recover`, where the loop gives 0.
* `pipeW` bounds speculation with *chunked* windows: `w+1` layers, scan them, then speculate the
  next window. The sliding window `slide`, which speculates item `i+w+1` as soon as item `i`
  commits (reading through the layers still in flight), is proved too: `slide_eq_recover` keeps
  the invariant "the window is `specLayers` of the next `min (w+1) m` items over the committed
  state", using `specLayers_snoc`, and `slide_correct` gives the loop as written. The mutant
  `slideStale` speculates the refill over the committed state instead of through the layers in
  flight; `slide_stale_breaks` shows it gives 2 where the loop gives 3 (`wCfg 3`, `w = 1`).
* The model is sequential and pure: states are functions and layers are values. It has no
  tasks, memory ordering or cost of re-speculation. No Rust runtime implements `scan`; that
  emitted code refines it would be part of P5 (`gen_ok`), which is OPEN.
* The guard recomputes the prefix (§7). §7c proves the stamped sliding window equal to `recover` and the loop for a fixed epoch; §7d extends it to foreign writes between items, provided every unbumped write is a no-op (`CleanW`), and derives that from `LoopCounter`'s `Clean`.

## 7c. A stamped window (`LoopStampWindow.lean`)

A window can share an epoch: `SInv` says `stamp ≤ v`, and if `stamp = v`, its
layers equal `specLayers` over the current committed state. Old windows may contain
arbitrary buffers. **Proved:** `stampCommit_eq` gives `bstep` for a nonempty window
and active item (`a < c.n`). The fresh path still checks `guardX`; a stale epoch
recovers by running prefix then rest on the untouched state. Epoch equality alone
does not establish semantic silence.

**Proved:** `stampWindow_init` initializes this invariant; `stampWindow_bump`
invalidates all older layers regardless of their contents. `stampCommit_stale_breaks`
checks a missed bump: the accumulator changes from 0 to 4 while the stamp stays 0;
committing the old layer gives 1, whereas the original step gives 5.

**Tested:** Lean 4.22, `lake build LoopStampWindow`, trs
`j261211074821791-1264368-0`, exit 0. Each declaration reports only
`propext`, `Classical.choice`, `Quot.sound`. Exact axiom-message guards pin that set.

**Proved:** the full transition. `stampSlide` is `slide` while the window's stamp
equals the epoch `v`. Otherwise it runs item `a` exactly as `recover` does and
re-speculates a fresh window stamped `v`. `stampSlide_eq_recover` holds from any
window satisfying `SInv`, fresh or stale. Its induction keeps `SInv` with the stamp
equal to `v` after every step: `specLayers_snoc` handles the refill, and
`stampWindow_init` covers the recovered windows. `stampSlide_correct` then gives
`run (opSpec c) k s` for `k ≤ c.n`.

**Mutant:** `slide_ignores_stamp_breaks` uses the probe's bumped window. `SInv`
holds there, with stamp 0 and epoch 1. Plain `slide` ignores the stamp and
commits 1. `stampSlide` gives 5, the value the loop gives.

**Tested:** trs `j261211081835480-1485319-0`: `lake build LoopStampWindow`
exits 0 with no warnings. All 7 `#guard_msgs` axiom guards pass, each with exactly
`[propext, Classical.choice, Quot.sound]`.

**Open (now partly closed by §7d):** here the epoch `v` is fixed for the whole run.
This result neither removes the semantic guard nor proves a runtime optimization.

## 7d. Bumps during the run (`LoopStampBump.lean`)

Now let writes from outside the loop land between items. An `Env` schedules at most one
foreign write before each item `a`: `e a = some (d, f)` applies `f` to the state `s` and,
if `d s`, bumps the epoch. The flag reads the state, as `LoopCounter`'s `d i b s` does, so a
write can bump only when it actually changes something. `recoverEnv` is the loop as written under the same writes;
`stampSlideEnv` is `stampSlide` with the write applied before each item. `Clean e` says
every scheduled write bumps in every state. `CleanW e` is weaker and is `LoopCounter`'s
`Clean` stated per write: if a write skips the bump in `s`, it leaves `s` unchanged. `Clean.cleanW` proves `Clean e → CleanW e`.

**Proved:** `interfere_SInv`: under `CleanW e`, a write keeps `SInv`. A bumped write may
change the state, but the epoch moved past the stamp, so the window can only be stale
(`stampWindow_bump`). An unbumped write leaves the state as it was. `stampSlideEnv_eq_recoverEnv`: under `CleanW e`, from any `SInv`
window, the stamped sliding window equals the loop under the same writes. The induction
is §7c's, run after the write. `recoverEnv_none`: with no writes it is `recover`, so §7c
is the special case.

**Mutant:** `stampSlideEnv_missed_bump_breaks`. One unbumped write moves the accumulator
from 0 to 4 before item 0. `CleanW` fails, and the fresh-looking window commits 1 while
the loop under the same write gives 5. `cleanW_not_clean`: an unbumped `id` write meets
`CleanW` but not `Clean`, so the weaker hypothesis covers strictly more schedules.
`cleanW_state_flag`: the write that clears location 0, bumping only when `s 0 ≠ 0`, meets
`CleanW`. The same write meets neither `Clean` nor, with its flag fixed at `false`, `CleanW`.
So the flag's state dependence is used, not just allowed.

**Tested:** Lean 4.22, `lake build LoopStampBump`, trs `j261211100308139-2073465-0`,
lake exit 0 asserted inside the job, no warnings. All 4 `#guard_msgs` axiom guards pass,
each with exactly `[propext, Classical.choice, Quot.sound]`. After the `CleanW` change (#830):
trs `j261211103311092-2231361-0`, exit 0, 5 guards pass; `cleanW_not_clean` uses no axioms.
After state-dependent flags (#831): trs `j261211103903904-2272772-0`, exit 0, 6 guards pass;
`cleanW_state_flag` uses `[propext, Quot.sound]` (funext).

**Instantiated (#834, `LoopStampCounter.lean`):** `counterEnv n f g d site` schedules step `i`
of a counter-guarded loop before item `a`. The flag is `i < n && d i (f i s) s` and the write is
`sstep n f g i`. `Clean.cleanW` derives `CleanW` from `LoopCounter`'s `Clean g d` for any
schedule. `interfere_counterEnv` shows that under `CInv`, the slot's (epoch, state) is exactly
that loop's `cstep` (counter, state). `stampSlide_counter_eq` gives the window equal to the loop
under those writes. Mutant `counterEnv_no_bump_breaks`: `LoopVersion`'s `s true += 1` site,
never bumping, is neither `Clean` nor `CleanW`. Importing both chains needed two renames:
`LoopVersion`'s mutant `mf/mg` became `vf/vg`, which had clashed with `LoopLane`, and
`LoopStampBump`'s all-bump `Clean` became `AllBump`. **Tested:** trs `j261211110128746-2398074-0`,
exit 0, with 4 new guards passing. `LoopVersion`, `LoopCounter` and `LoopStampBump` were rebuilt
after the renames.

**Open:** at most one write lands between items, and it is sequential, with no concurrent
tearing. No Rust code changed; P5 remains open.

## 7e. A generated loop's early exit: `CharonReplayOwLoop.lean`

§7 made the guard an `XOp.exit`. This section applies that to a body Charon generated from Rust:
`replay_ow`, which copies `val_i` into the output slot `s_i` while the flag `ok_i` is nonzero
and returns `val_j` at the first `ok_j = 0`.

**Definition.** `guardedSlot k` is an `XOp` whose exit fires when `ok_k = 0`, with payload
`val_k`. Its operation copies `val_k → s_k` only when `ok_k ≠ 0`. Program order is
`guardedUpTo n = [guardedSlot 0, …, guardedSlot (n-1)]`.

Why the copy must be guarded: `seqX` runs the operation on both exit branches. An unguarded copy
at the exit therefore commits the failing slot.

**Proved (Lean, #1332, psync hub `claude/psync-p3-loops-4` at 29460ee):**

* `upTo_frame`: slots write only `s_k`, so the guards and payloads stay the snapshot's.
* `guardedUpTo_pass`: if every guard below `n` passes, `seqX` commits `runAll (upTo slot n)` and
  does not exit.
* `guardedUpTo_prefix`: for **any** slot count `n`, if the first failing guard is at `j < n`,
  `seqX` commits exactly `runAll (upTo slot j)` and exits with `val_j`. The proof is by induction
  on `n` through `seqX_append_none`/`seqX_append_some`.
* `guardedReplay_prefix` is the `n = 3` instance. `replay_ow_seqX` uses it to show that the
  generated body agrees with that `seqX` on the output slots 3..5, the exit value and the
  return code.
* Mutant `unguarded_not_prefix`: `unguardedSlot` has the same exit but always copies. With
  `ok_0 = 0` and `val_0 = 1`, it commits `s_0 = 1`, which falsifies the prefix.

**Tested:** build trs `j261213034121381-1897707-0` rc0; `check-all.sh` trs
`j261213034334740-1912183-0` rc0, 55/55, no `sorryAx`.

**Limit:** the general `n` holds for the abstract guarded `seqX`. The bridge to Charon's
generated body stays at its three generated slots; a body with a symbolic slot count is open.
The equalities are on the output slots, the exit value and the return code, not all of memory.

## 10. Map

```text
Loops (L1, mutant) ─► LoopPerm (any order) ─► LoopLane (family, invariant) ─► LoopGuard (guard = exit)
                                                                                   ├► LoopVersion (stamp) ─► LoopCounter (write counter)
                                                                                   ├► CharonReplayOwLoop (generated exit, any n)
                                                                                   └► LoopRecover (discard) ─► LoopBuffer (buffer, layers) ─► LoopStampWindow (epoch) ─► LoopStampBump (bumps in run)
      │                    ▲                                                     
      └► LoopRegion ◄─ LoopCert          LoopSlots ─► LoopBridge (slot bookkeeping)
                                              └► LoopPoll (poll body) ─► LoopPanic (panic, R3)
                                              └► LoopImpure (R2 counterexample)
```

What is proved: the rewrite equals the loop as written under (a)+(b), for every interleaving and
item count; (b) is necessary; a guard makes (b) unnecessary, and a write-counter guard does so
with only a per-write-site obligation (`Clean`). A fired guard is recovered from any state, and
pipelined layers that drop everything at and above the fired item equal that recovery (§7b). `poll`'s hand model
refines the slot model, with and without a panic. What is open: that the emitted Rust is the
model (`gen_ok`, P5), including R2 and the hand model of `poll` itself.
