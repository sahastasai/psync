# #1631 verdict: axioms of guard_exits_commit and recover_correct at f99d291

**Tested** (fresh build, trs j261214031608946-3011280-0, TRS_RC=0): `git archive f99d291 verify`
into an empty /mnt/ssd/tmp/panini-1631-fresh (no .lake, so no reused oleans), Lean/Lake 4.22.0,
`lake build LoopGuard LoopRecover` BUILD_RC=0 (all closure modules "Built", none replayed), then
`lake env lean Probe.lean` PROBE_RC=0:

- PsyncLoop.guard_exits_commit: [propext, Classical.choice, Quot.sound]
- PsyncLoop.recover_correct: [propext, Classical.choice, Quot.sound]

No sorryAx and no user axioms. This matches the earlier probe over existing oleans (probe.out).
Log: fresh.out. Runner: run.sh.
