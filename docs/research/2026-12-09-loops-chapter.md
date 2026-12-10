# Loops: what psync proves about a prefetched `for` loop

*A reader's guide to `verify/Loops.lean` … `verify/LoopPanic.lean` (P3). Read it top to bottom:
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

The bound never appears in a theorem: it only chooses *which* interleaving runs, and the theorems
hold for all of them.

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
It pays only when comparison is cheaper (a version number, a footprint check).

**Status 2026-12-09:** `run_opModel`, `guard_prefetch_end_to_end`, `wCfg`, `wCfg_end_to_end`,
`wCfg_two_example` (LoopGuard.lean:297–358, commits de43cfb/bd37116 on
`claude/psync-p3-loops-2`) are **unbuilt**; board #316 waits on their build and a scope review.

## 8. Loops inside programs: `LoopRegion.lean`, `LoopCert.lean`

`LoopRegion` makes a prefetched loop (fission `c`, prefetch `p`, rest `r`) a step of the same
`PsyncLane.Program` as rewritten regions (`LoopRegion.agree`, built on `loop_seq`). `LoopCert` is
what `psync-cert` writes for a loop and `checkLoop` the decidable checker: `pp` (a), `rp` (b),
`pc`/`rc` (independence from the carried part), `deadOK` (exits). `countedFanOut_hidden_ok` is a
checked instance.

## 9. From the model to `poll`: `LoopPoll.lean`, `LoopPanic.lean`

`LoopSlots` admits item `xs[results.length]`; the runtime's `JoinAllBounded::poll`
(`src/graph_rt.rs`) calls `iter.next()` instead. `LoopPoll` models one iteration of `poll`'s body
as a `PollStep`: an admission, or one `retain_mut` pass (`pass`) that completes the futures a
`ready` predicate picks. A ghost counter `consumed` records how many items `iter` has yielded, and
the invariant `RInv` says `consumed = results.length ≤ xs.length`. Then:

- `pollStep_sim` / `pollSteps_sim`: every `poll` run is a run of `LoopSlots.Steps` (obligation R1
  of `handoff/panini_401_joinall_poll_map.md`; a pass that completes k futures is k `complete`s).
- `poll_final`: once `iter` is exhausted and nothing is in flight, the slots are `xs.map f` in
  input order (R4, R5).

`LoopPanic` adds the panic (R3). Each input's outcome is `g x : Except P Z`; a panicking future
writes its slot and stops admission (`stopped := true`). `poll_panic_final`: when nothing is in
flight and admission has ended, by a panic or by exhaustion, replaying the slots in order is
`xs.mapM g`, the sequential loop, which stops at the first panic in input order. Two examples
check the statement: the `MStep` mutant stops admission without a panic and replays `ok [1]`
instead of `ok [1, 2]`, and a two-item run whose first item panics reaches the panic branch.

Example: inputs `[1, 2]`, item 1 panics. `poll` admits 1, the pass completes it with `error ()`
and stops admission; 2 is never consumed. The replay is `error ()`, as is `[1, 2].mapM g`.

Limits: both files model `poll` by hand; tokens, wakers and `bound` are left out (they decide
only *when* items are admitted). R2, that a future's output is `f` of its input, is a construal
from the source, not a theorem.

## 10. Map

```text
Loops (L1, mutant) ─► LoopPerm (any order) ─► LoopLane (family, invariant) ─► LoopGuard (guard = exit)
      │                    ▲                                                     
      └► LoopRegion ◄─ LoopCert          LoopSlots ─► LoopBridge (slot bookkeeping)
                                              └► LoopPoll (poll body) ─► LoopPanic (panic, R3)
```

What is proved: the rewrite equals the loop as written under (a)+(b), for every interleaving and
item count; (b) is necessary; a guard makes (b) unnecessary. `poll`'s hand model
refines the slot model, with and without a panic. What is open: that the emitted Rust is the
model (`gen_ok`, P5), including R2 and the hand model of `poll` itself.
