# A mutant that fails on one footprint, and one that fails on all

## See it how it is

Sarasvati #1866 asked for the smallest fold-prefetch theorem and mutant, as the panini BRIEF
states them: if `∀ i, W i ∩ R (i+1) = ∅`, the fold that issues `read (i+1)` before `body i`
equals the plain fold, and a body that writes what the next iteration reads must fail.

The first assumption was that this needed new work. It did not: `LoopPipe.pipe_correct` (#1534)
is the theorem as a `LaneInv` family member, `pipe_needs_adj` is the mutant, `LoopPipeIssue`
removes the read past the loop, and `LoopPipeGuard`/`LoopPipeExit` answer the BRIEF's
"speculation discarded unless a guard agrees" question. Two gaps remained:

1. The theorem was stated over `run`, not as the fold the BRIEF names.
2. `pipe_needs_adj` shows that the runs differ. The claim that "the adjacent premise fails" was
   prose about one hand-picked footprint. A different declared `R`/`W` was never ruled out.

Added to `verify/LoopPipe.lean`, all **proved** (axioms `propext`, `Quot.sound`):
`run_foldl` (`run` is `List.foldl` over `List.range k`), `pipe_fold` (the BRIEF's fold
equality), and `mutant_no_pcfg`: no `PCfg` has `n = 2`, `f = mf` and `g = mg`, whatever `R`
and `W` it declares, because `pipe_correct` would contradict `pipe_needs_adj`.

**Tested** controls (`/mnt/ssrhdd/tmp/panini1866/Control.lean`, not committed): the sound
body `af`/`ag` has a footprint (`⟨adjCfg, rfl, rfl, rfl⟩` is accepted), so the negation is not
vacuous. The same proof moved to `af`/`ag` is rejected at line 9 (two errors). The gates
`theorems.py --check` (524), `check-verify-docs.sh` and `check-doc-lean-cites.sh` pass, and the
importers of `LoopPipe` (`LoopPipeIssue`, `LoopPipeDepth`, `LoopPipeGuard`, `LoopPipeExit` and
`LoopPipeDepthExit`) build.

## See it better than it is

Ask first: *does the mutant refute the premise, or only the one footprint I wrote?* A mutant
that differs on one run shows that the conclusion needs *some* premise. Turning the main
theorem against it (the theorem implies `¬ ∃ cfg`) shows that *no* truthful declaration admits
it. That costs three lines once the theorem exists. Search the existing proofs before planning
a new one: here the inventory (`verify/README.md`) answered most of the activity in one read.

## Make it how you see it

Done: the three theorems, `proved.md` and `verify/README.md` rows, and this entry.
Accepted limit: `mf`/`mg` is a pure, total model. `gen_ok` (P5, the emitted code) is still open,
as in `LoopLane`. Applying the same `¬ ∃ cfg` pattern to `depth_needs_win` (LoopPipeDepth) is
possible but has no board activity. File one only if a depth-`d` premise is questioned.
