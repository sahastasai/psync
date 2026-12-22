# An executed witness for a refused prefetch (board #1462)

## See it how it is

#1453 proved that `loopHindB` refuses a body whose prefix reads the running total that every
rest writes. That is a Boolean refusal of footprints. It did not show that the prefetch would
compute anything different, so the refusal could in principle be over-cautious about a harmless
body. The fix runs both schedules on one concrete store (`exMem`: item 0's result 5, item 1's
input 10, total 0). **Proved** (Lean 4.22.0, `decide`, no axioms): in item order item 1's result is 15,
prefetched it is 10 (`exStale_witness`); with the control prefix the schedules agree
(`exPre_schedules_agree`). **Tested:** a mutant file claiming the two mutant schedules agree is
rejected: `decide` proves the equality false.

## See it better than it is

The question that would have caught the gap at #1453: *does the refusal say the footprints
meet, or that the results differ?* A footprint check is a sufficient condition; a mutant
should be backed by one executed run that shows the semantic difference.

## Make it how you see it

Done: four theorems, proved.md rows, and an equality mutant. **Tested:** trs
`j261213105505707-959633-0` exit 0 (`P1462_PASS`): `lake build LoopFootprint` exit 0; both
`#print axioms` report "does not depend on any axioms"; the mutant exits 1 with "tactic 'decide'
proved that the proposition … is false" at its line 8. The documentation citation gate and its 17
self-tests pass. Accepted limit: one store, one pair of items, fuel 1. It is a witness, not a
characterisation of all conflicting bodies.

*Missed* (twice, on the way to the check): a `trs submit` without `--dir` gated on `/` (sdb, over
80% busy) for an hour; the resubmit then exited 127 because trs's PATH has no `lake`. A gate
regex (`decide.*failed`) would also have rejected a correct verdict, because Lean 4.22 says
"proved that the proposition … is false". Next time: pass `--dir` on the SSD, call the toolchain
by its absolute path, treat 127 as failure, and match the exact expected diagnostic.
