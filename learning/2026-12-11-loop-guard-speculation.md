# Guarded prefetch: a speculation kept only if a guard agrees

## See it how it is

P3 loops (BRIEF item 4): a loop rewrite issues `read (i+1)` before `body i`. The unguarded
rewrite (`LoopLane`) uses the prefetched value unconditionally, which is correct only when the
macro's `indep` rule holds: no rest writes what a later prefix reads. `lane_needs_indep` is the
mutant that shows the rule is needed.

The question: if the prefetch is treated as a speculation, does a guard that recomputes the
prefix at use and compares make the rewrite correct without `indep`?

Result (`verify/LoopGuard.lean`, imported by `All.lean`):
- `guarded_prefetch_correct`: keeping the prefetched value only when it agrees with the recomputed
  prefix gives the spec, with no `indep` hypothesis.
- `guard_silent_model`: an Exits-style replay. If no recorded exit fires, the unguarded run equals
  the spec's run.
- `mutant_fires`: on a mutant that writes what the next iteration reads, the recorded exit fires
  at item 1, so the guard catches it.
- `indep_silent`, `indep_via_guard`: on loops the macro accepts, the guard reduces to `indep`.

Separately, the `*_breaks` mutants in `LoopBuffer.lean` and the other Loop files each state their
failure as a `≠` conjunct (#912), so a mutant that accidentally equals the spec cannot pass.

## See it better than it is

The first pass proved the guarded claim as a model and stated it for one prefetch shape. The
guard costs the read the prefetch was meant to hide. The writeup should have said that cost
up front, not only in the file header (LoopGuard.lean:29). A reader who starts from the theorem
name could take `guarded_prefetch_correct` as a free speedup.

Also: the unused `List.tail` simp argument (#916) sat in a proof for a while before a build
warning surfaced it. A lint pass on `verify/` at the end of each bundle would have caught it sooner.

## Make it how you see it

- The next loop-rewrite PR states the guard's read cost next to the theorem name, in the same
  file, not only in the header.
- Add a lint gate for unused simp arguments to the psync `verify/` build.
- Keep the mutant-verdict discipline: every new guard or prefetch theorem ships with a mutant that
  must fail, and the failure is checked by the trs gate, not by reading.

Evidence: `verify/LoopGuard.lean` (theorem names above), `verify/All.lean` (import present),
sarasvati activity #934 (fallback, done only after this file is committed and pushed).
Limits: this is a model. The Rust/Prusti binding and the real guard's read cost are not proved.
