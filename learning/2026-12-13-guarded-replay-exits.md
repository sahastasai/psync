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
**Limit (superseded by 2b1fa38):** the prefix lemma was first a three-case match for this
generated loop. **Proved (Lean, 2b1fa38, build trs j261213034121381-1897707-0 rc0; check-all.sh
trs j261213034334740-1912183-0 rc0, 55/55):** `guardedUpTo_prefix` holds for any slot count `n`,
by induction with `seqX_append_none`/`seqX_append_some` and `upTo_frame`;
`guardedReplay_prefix` is its `n = 3` instance.

## See it better than it is

Ask whether the exit is checked before or after the operation before choosing an
encoding. Exits.lean actually has `exits_commit`; the earlier checkpoint saying
otherwise was incorrect. `exits_restrict` requires `SpecSafe`, which a writing
suffix does not automatically satisfy.

## Make it how you see it

Drafted guardedSlot and guardedSlot_zero; retained replay_ow_exit_not_next unchanged.
Done: the successful guard case, the finite committed prefix and the bridge to the generated body.
Done (2b1fa38): the general-`n` derivation and the unguarded-exit mutant `unguarded_not_prefix`.
Next: a Charon body with a symbolic slot count, so the generated bridge uses
`guardedUpTo_prefix` beyond `n = 3`. The loops chapter §7e records this result.
Do not infer a full-memory equality from the existing
three output-slot equalities.
