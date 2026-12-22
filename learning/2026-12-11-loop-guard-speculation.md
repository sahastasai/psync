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
- `indep_silent`: for `c : Cfg` (which carries `indep`), an initial world satisfying
  `Prefetched c.n c.f w`, and `i < c.n`, the guard does not fire along the unguarded run.
  `indep_via_guard` derives, from these premises, that the unguarded model's run equals the
  specification's run for `k ≤ c.n`.

**Cost boundary (tested by source inspection, LoopGuard.lean:41):** `guardStep` tests
`w.2 i = f i w.1`, so every in-bound step evaluates the read `f i w.1` that the prefetch was
meant to hide, hit or miss. The model establishes guarded correctness, not a speedup. A real
guard pays only when its check is cheaper than that read (for example, a version number or
the read set's footprint); that the emitted Rust runs such a check is the open `gen_ok` (P5).

Tested by source inspection (sarasvati #1077): the book had attributed whole-run equality to
`guard_eq_spec`, whose conclusion is equality of one step, and omitted the initial `Prefetched`
premise from `indep_silent`. The book now names `guarded_prefetch_correct` for whole runs and
states both the initial-buffer condition and the item bound. Its separate `guardX` paragraph
states the prefix fixed-point check and the no-exit, bounded-run conclusion; it claims no
recovery after an exit. The Lean declarations and proof bodies are unchanged.

Separately, the `*_breaks` mutants in `LoopBuffer.lean` and the other Loop files each state their
failure as a `≠` conjunct (#912), so a mutant that accidentally equals the spec cannot pass.

## See it better than it is

Missed (#1102): the first draft of the cost note said `f i w.1` is evaluated again only on
a mismatch. Line 41 evaluates it in the comparison on every step. Assumed: the guard's cost
is the miss path. Question that catches it: which terms does the `if` condition itself evaluate?

The first pass proved the guarded claim as a model and stated it for one prefetch shape. The
guard costs the read the prefetch was meant to hide. The writeup should have said that cost
up front, not only in the file header (LoopGuard.lean:29). A reader who starts from the theorem
name could take `guarded_prefetch_correct` as a free speedup.

Also: the unused `List.tail` simp argument (#916) sat in a proof for a while before a build
warning surfaced it. A lint pass on `verify/` at the end of each bundle would have caught it sooner.

Missed (#1054 audit, fixed in #1077): naming a theorem and reading its summary did not check
its quantifiers. The question that catches this is: does the conclusion compare one step or
whole runs, and which initial-state hypotheses does the theorem actually take?

## Make it how you see it

- The next loop-rewrite PR states the guard's read cost next to the theorem name, in the same
  file, not only in the header.
- Add a lint gate for unused simp arguments to the psync `verify/` build.
- Keep the mutant-verdict discipline: every new guard or prefetch theorem ships with a mutant that
  must fail, and the failure is checked by the trs gate, not by reading.
- Completed in #1077: reconcile the book with the exact step/run signatures and the
  `Cfg`/`Prefetched` premises. For future theorem summaries, check the conclusion and each
  hypothesis before describing the result. This documentation correction adds no proof result.

Evidence: `verify/LoopGuard.lean` (theorem names above), `verify/All.lean` (import present),
sarasvati activity #934 (fallback, done only after this file is committed and pushed).
Limits: this is a model. The Rust/Prusti binding and the real guard's read cost are not proved.
