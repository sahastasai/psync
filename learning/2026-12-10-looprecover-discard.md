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
