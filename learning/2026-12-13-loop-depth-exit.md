# Depth-d guard as an exit (#1571)

## See it how it is
`LoopPipeDepth` needed the static window premise `win`. Depth one had already dropped its premise
with a run-time guard (`LoopPipeGuard`) and read that guard as an Exits exit (`LoopPipeExit`).
Question: what must a depth-d guard promise, and what does a clash replay? Answer: `clash_sound`
covers the whole window `i < j ≤ i+d`, and a clash re-reads every window slot on the new state
(`refill`). With that, `keep` splits on the clash: refilled slots hold by construction, kept
slots by `clash_sound` plus `Inv i`. The Silent/SilentU/Exits chain then copied over unchanged.
It built on the first trs run (j261213215324023-939335-0).

## See it better than it is
The depth-one files were written against `uStep`/`GCfg`; the depth-d copy duplicates ~80 lines
(`diterX`, `dpipeX`, `dpipeX_silentU`). The exit chain only uses "a step function and a Bool
guard evaluated on its pre-state"; stating it once over that would serve both depths.

## Make it how you see it
Open: factor the Exits chain over an arbitrary step and guard, with depth one and depth d as
instances. The mutant `tight` shows a sound guard need not fire everywhere: only item 0 clashes.
