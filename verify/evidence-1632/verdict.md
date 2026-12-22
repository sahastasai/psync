# #1632 verdict: the loop mutant rejects a prefetch that writes the next read (tested)

The mutant is `Psync.prefetch_needs_independence` in `verify/Loops.lean:181` at f99d291. `LoopMutant.lean` only holds the generic `pins_ne` lemmas.
- Body: `r 0 = bump 0` writes location 0. `p 1 = copy 0 2` reads location 0. So writes(body 0) ∩ reads(1) = {0} (Probe.lean, first `example`).
- The theorem proves `¬ Independent (r 0) (p 1)`, so the premise of `prefetch_seq`/`prefetch_correct` is false.
- Fold equality breaks: from the zero state, location 2 is 1 sequentially and 0 prefetched (Probe.lean, two `example`s).
- Axioms: prefetch_needs_independence = [propext, Quot.sound]. prefetch_seq and prefetch_correct = [propext, Classical.choice, Quot.sound]. No sorry.
- Runs: probe trs j261214041700688-3384668-0, PROBE_RC=0 (probe.out). Negative control trs j261214041823829-3389392-0, claiming prefetched = 1, gives CONTROL_RC=1 "unsolved goals ⊢ False" (control.out).
- Oleans come from the #1631 fresh git-archive build of f99d291 (/mnt/ssd/tmp/panini-1631-fresh).
