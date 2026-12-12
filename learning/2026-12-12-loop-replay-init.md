# opLane Init from poll's result vector (#1212)

## See it how it is

`opLane`'s `Init` (`Fresh c 0`) was proved from an abstract prefix level, not from what `poll` computes:
slot `j` holds prefix `j` run on the snapshot `s0`. `verify/LoopReplay.lean` closes that gap. `Overlay`
writes one op's snapshot result over the running state. `replay_eq` proves that replaying the slots in
index order equals `runAll (upTo p n) s0`, given pairwise independence. `poll_init` then gives `Fresh c 0`.
The mutant `replay_needs_indep` proves that the replay differs when independence is dropped.
**Proved:** gate `c1212/run.sh` C1212_PASS (trs j261212134323362-420499-0). Axioms: propext,
Classical.choice, Quot.sound. **Construal:** the hand model of `poll`. The replay is a relation, not
translated from Rust.

## See it better than it is

The first commit left the module out of the lakefile roots and `All.lean`, so `check-all.sh` would have
failed. Next time, add the root and the import with the file and run `check-all.sh` in the same gate.
`trs run` also needs `--` before the command. Without it the run fails at once, which wastes a queue slot.

## Make it how you see it

Done: added the root and `All.lean` import, and gated them with `lake build LoopReplay` + `check-all.sh`
(`c1212/roots.sh`). Remaining: translate `poll` itself, either with Charon or by hand, so the replay
relation is derived rather than assumed. Not this activity.
