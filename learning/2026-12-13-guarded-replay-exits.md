# Guarded replay and Exits (#1332)

## See it how it is

**Tested (source inspection):** `seqX` in `verify/Schedule.lean` executes the operation
on both exit branches. Attaching an exit to an unconditional copy would commit the
failing slot, contradicting `replay_ow_exit_not_next`. Draft `guardedSlot` suppresses
the copy when `ok_i = 0`. Its read footprint includes the destination because the
identity branch retains its old value while the static write footprint includes it.
**Proved (Lean, trs panini-1332-guard-r3 rc0, log `verify/evidence-1332/guard-r3-build.log`):**
`guardedSlot_zero`, `guardedSlot_nonzero`, `guardedReplay_prefix` (seqX of the three guarded
slots = `runAll (upTo slot j)` plus exit payload `m (2,[j])`) and `replay_ow_seqX` (generated
`replay_ow` agrees with that seqX on output slots 3..5, exit value and return code). Axioms ⊆
{propext, Classical.choice, Quot.sound}; no sorry.
**Limit:** the prefix lemma is a three-case match for this generated loop, not yet derived from
`exits_commit`/`exits_restrict` for general `j`.

## See it better than it is

Ask whether the exit is checked before or after the operation before choosing an
encoding. Exits.lean actually has `exits_commit`; the earlier checkpoint saying
otherwise was incorrect. `exits_restrict` requires `SpecSafe`, which a writing
suffix does not automatically satisfy.

## Make it how you see it

Drafted guardedSlot and guardedSlot_zero; retained replay_ow_exit_not_next unchanged.
Done: the successful guard case, the finite committed prefix and the bridge to the generated body.
Next: a general-`j` derivation through Exits.lean and an unguarded-exit mutant.
The full activity remains open. Do not infer a full-memory equality from the existing
three output-slot equalities.
