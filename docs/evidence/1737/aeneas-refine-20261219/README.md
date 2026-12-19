# #1737: Aeneas `replay` refines `sequential` (2026-12-19)

**Proved author-side** (Lean 4.36, Aeneas lib b89ab1e, mathlib fc4f59e; no sorry; axioms propext,
Classical.choice, Quot.sound only, enforced by the axiom gate in `aeneas-refine-check.sh`):

- `replay_refines_sequential`: for outcomes `os`, replay items `items.val = os.map encItem` (what `enc`
  produces, `enc_eq`), slice `s.val = os`, and `|out| + |os| ≤ U32.max`, the Aeneas translations of the V1
  sync `replay` and the reference `sequential` (a plain `?` loop) both return `ok r` for the same `r`, and
  `r` is the first-error `?` fold `seqSpec os out.val`.
- Building blocks: `replay_loop_spec`, `sequential_loop_spec` (slice iterator: the remaining items are
  `slice.val.drop i`), `replay_state_loop_spec` (from e54a9e3), `toList_inj` (via `alloc.vec.Vec.ext`).

**Tested negation controls** (`aeneas-refine-neg.sh`, trs j261219210317979-941539-0, NEG_RESULT=PASS):
control passes; each mutant fails in the proofs (first error after the generated definitions):

| mutant | change | first failing theorem |
|---|---|---|
| m1 | `replay_state` pushes a value after the first error | `loop_err` |
| m2 | `replay` swallows the error (returns `Ok out`) | `rloop_err` |
| m3 | `sequential` skips an `Err` instead of stopping | `sloop_err` |
| m4 | wrong spec: the error case keeps `e` in the prefix | `replay_state_loop_spec` |
| m5 | one proof case replaced by `sorry` | axiom gate (`non_std=sorryAx`, rc 3) |

Check run: trs j261219205128690-862111-0 (`refine-r4.log`, 21 theorems, 21 reported). The first neg run
(j261219200056346-508569-0, `neg-r1-summary-failed.txt`) had a failing control; its mutant verdicts are void,
which is why the script now voids mutants unless the control passes.

**Limits.** This is about the V1 source (`rt::resume(p)` replaced by `match p {}`; see
`../aeneas-20261219`), not the emitted text byte-for-byte; the V1 ≡ emitted step is an argument, not a proof.
Aeneas's library models of `Vec`/`IntoIter`/slice `Iter` are trusted. `out` length bound is a hypothesis.
No Prusti result here. No production emitter change.
