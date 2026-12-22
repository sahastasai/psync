# llbc2lean dropped the post-join statement from else-if arms (#1274)

## See it how it is

`replay_all_ok` on the generated `CharonReplayOw.body1` would not close: simp stalled with fuel
running out inside the loop. I first took this for a simp problem (missing `reduceIte`, `append_nil`,
memory chains left unreduced) and spent three passes on simp sets. The cause was the translator.
`scripts/charon/llbc2lean.py` translated each `Switch` arm on its own and used the arm's `returned`
flag to decide whether to append the statements after the join. An arm holding a nested `if` reported
`True`, because the nested switch had already consumed its own continuation, so the loop's `i += 1`
was dropped from the else-if arms. The generated loop then spun at `k = 1` until fuel ran out, and
`replay_all_ok` as stated was false for that body.
**Fix:** each arm is translated as `translate(arm + rest)`; `Return`/`Break`/`Continue` still stop before
`rest`. **Tested:** regenerating `replay_ow` gives all three slots their `7 := 7 + 1`; regenerating
`replay/` is byte-identical before and after. **Proved:** `replay_all_ok`, `replay_err1` (axioms propext,
Quot.sound), `mutant_loses_slot0` (no axioms) on the regenerated body; `CharonReplayOwLoop.replay_ow_runAll`
instantiates `LoopReplay.replay_eq` on it. The theorem is the regression test: a translator that drops
the increment again makes `replay_all_ok` fail to build.

## See it better than it is

When a proof about generated code stalls, first evaluate the generated code on a concrete input
(`decide +kernel` on `m0`, or read the loop body for the induction variable's update in every arm).
That check takes one minute and would have shown the missing increment before any simp tuning.

`CharonReplayOwLoop.lean` was first committed unbuilt and used Mathlib tactics (`split_ifs`,
`interval_cases`, `le_rfl`); `verify/` has no Mathlib, so the check-all gate failed in 3 s. Check the
new file with `lake env lean FILE` (seconds, existing oleans) before committing it.

## Make it how you see it

Done: translator fix and regenerated `CharonReplayOw.lean` (740cf3b), `CharonReplayOwLoop.lean`
plus lakefile roots and `All.lean` imports, gated by `check-all.sh` + an axiom-count guard.
Remaining (not this activity): model `u32` `wrapping_add` instead of `Int`.
