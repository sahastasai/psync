# LoopRecover: what happens after the guard fires (#700)

## See it how it is
LoopGuard proved the guarded loop correct only when no exit fires (`guardX_silent_correct`), and
said "discard and recovery after a fired exit are not modelled" (LoopGuard.lean:288). `seqX` stops
at the first exit with the rest already run on a stale prefetch, so a fired exit had no meaning yet.
Fix: `recover` runs item `a` as the guarded rest when the exit is silent, else discards that output
and re-runs the item as written (`r a ∘ p a`) on the state before it. `recover_correct`: equal to
the loop as written from any state (no `Fresh`, no independence). `recover_silent`: equal to the
`seqX` run when nothing fires. Mutant `keep_breaks`: on `wCfg 1` the exit fires, recovery yields
5, keeping the speculative output yields 0.
Tested: trs j261210183314396-223207-0, `scripts/lean-gate.sh … LoopRecover` exit 0, 30 axiom reports OK.

## See it better than it is
The one-step lemma is the whole proof: a silent exit means `p a` is a no-op, so rest = spec step.
That fact was already in `guardList_silent`; recovery could have been stated alongside it in #373.
The first mutant proof failed because simp was given `hx` after unfolding `guardX`, which removes
the term `hx` rewrites; rewrite with the hypothesis first, unfold second.

## Make it how you see it
Model limit: the re-run uses the pre-item state, so the emitter must keep (or not yet overwrite)
that state when the rest runs speculatively; that is P5 (`gen_ok`), OPEN. Next: state the
discard as a write-buffered rest (writes held until the exit is known) and prove that buffering
discharges this obligation.

## Addendum: a bounded window (#771, 2026-12-11)
*See it how it is.* `pipe` speculated every item before scanning, so "only `w+1` layers in
flight" was an open boundary. `pipeW` pipes `min (w+1) m` items, then repeats from the committed
result. `recover_add` (recovery splits at any point) plus strong induction gives
`pipeW_eq_recover` and `pipeW_correct`. Mutant `pipeWStale`, which speculates every window from
the start state, gives 1 where the loop gives 6 (`stale_window_breaks`). Proved, axiom gate OK.
*See it better.* Two of three build failures were names: `Nat.strong_induction_on` is Mathlib,
and core v4.22 has `Nat.strongRecOn`. The third was `congr 1; omega` on a function equality. Rewrite
the count with `Nat.add_sub_of_le (Nat.min_le_right _ _)`.
*Make it so.* The chunked window is proved; a sliding window (speculate `i+w+1` when `i` commits)
is still open and would need a per-item invariant rather than a split.

**Addendum, 2026-12-11 (#786): the sliding window.**
*See it.* `slide` keeps up to `w+1` layers; when the bottom commits, it speculates one more item
over `viewThrough` of the layers in flight. The per-item invariant predicted above was enough:
the window always equals `specLayers c a (min (w+1) m) s` over the committed state `s`. The key
lemma is `specLayers_snoc` (speculating one more on top = the longer window). Proved; the first
trs build passed (j261211015339756-3023847-0, axiom gate OK).
*See it better.* The first trs submission never ran (io gate, sdb ~80% busy) and exited 0; only
`BUILD_RC`/`AXIOM_RC` lines in the log count as evidence.
*Make it so.* Next: a mutant that speculates the new layer over the committed state instead of
through the window, with a concrete counterexample.

## Addendum (sarasvati #880, 2026-12-11): is `k ≤ c.n` needed?
- *See it how it is:* the chapter listed `k ≤ c.n` as an assumption without saying whether it is needed. `recover` runs `p a`, `r a` at every index, while `opSpec` stops at `c.n`. `recover_needs_bound` (`wCfg 0`, input 5) shows 5 vs 0, so it is needed.
- *See it better:* write the counterexample for a premise in the same pass that writes the premise, so a boundary note is never just an assumption.
- *Make it so:* when a theorem gets an index-bound or freshness premise, add its `*_needs_*` mutant next to it.
