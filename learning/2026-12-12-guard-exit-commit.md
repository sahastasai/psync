# A prefetch is a speculation committed only when its guard is silent (#1122)

## See it how it is
The BRIEF asked whether a prefetch is a speculation that is discarded unless a guard agrees.
`exits_correct` needed `SpecSafe`, but a guarded rest always writes, so a fired guard is never
`SpecSafe`. Fix: check silence instead of assuming it. `exits_commit` takes any reordering `L`
with the recorded program's effect. If every slot decodes to `none`, the state off the slots
is `seqX`'s and `seqX`'s exit is `none`. `seqX_of_firstExit_none` reduces that run to plain
composition. `guard_exits_commit` instantiates it for `guardList c 0 k`, which gives
`run (opSpec c) k s`. Mutant `exits_commit_needs_none`: the exit fires and the replay differs from `seqX`.
Proved: trs j261212062523072-1748357-0, `verify/check-all.sh` rc 0, 0 sorry. Axioms are propext,
Classical.choice and Quot.sound; the mutant uses only propext.

## See it better than it is
The answer was already split across `guardX_silent_correct` (silent ⇒ spec) and
`recProg_agree` (slots record the outcomes). The new step only composes them. Ask first
"which existing lemma gives the right side once the exit is known to be none?", then compose.

## Make it how you see it
Done: theorems, mutant, and a loops-chapter paragraph (recovery section). Remaining limit: `hL` is a semantic
equality of runs. Deriving it from an independence certificate on `L` is LoopPerm's job,
and Rust emission (`gen_ok`, P5) is still OPEN.

Review (2026-12-12, fresh consult `review-1122b.out`): the first mutant used the no-slot
`outcomes`/`seqX` model, so it did not instantiate `exits_commit`'s premises; and the book said
items record exits, which is `recProg`'s model, not a check. Fixed with
`exits_commit_needs_none_slots` (all premises but `hnone`, `L = recProg`) and a model-scoped
sentence. Better: state the mutant against the theorem's own hypotheses from the start.
