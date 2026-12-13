# Depth-d prefetch window (#1569)

## See it how it is
The proof map listed the depth-d pipeline as unmodelled: only depth one (`LoopPipe`) and
all-at-entry (`LoopLane`) were proved. I generalised `pipeStep` to issue `read (i+d)` and asked
what the invariant must hold. Depth one's `keep` never used `Inv i`; at depth d it must, since
slots `i+1 … i+d-1` were read in earlier steps. Invariant: every slot in the window
`[i, i+d) ∩ [0, n)` holds `f j s`. Premise: `W i ∩ R j = ∅` for `i < j ≤ i+d`; the bound is
`≤`, because slot `i+d` is read in the same step, before `body i`. LoopAdjacent's counterexample
is exactly the depth-2 mutant. First build failed once on `0 + d` vs `d` in `init_inv` (omega).

## See it better than it is
The two existing premises (adjacent, `Cfg.indep`) are the ends of one family, indexed by d.
Seeing that first would have let `LoopPipe` be the `d = 1` instance from the start.

## Make it how you see it
`depth_one` (rfl) and `ofPipe` record the instance relation. Open: the guarded form, where a
window clash is an Exits exit, as `LoopPipeExit` is for depth one.
