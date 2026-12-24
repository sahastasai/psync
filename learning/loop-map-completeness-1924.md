# The loops proof map drifted from verify/

## See it how it is

`docs/research/loops-proof-map.md` said "The 28 `verify/Loop*.lean` files ... Each one
imports only files listed above it." **Measured** on main 7b84d57: 31 files and 30 rows.
`LoopSlotOrder.lean` (#1596) had no row. The import claim was also false: `LoopGuard`
(section 3) imports `LoopPerm`, which was listed in section 5. The cite check
(`check-doc-lean-cites.sh`) only checks what the map says. It cannot notice what the map
leaves out, so both errors passed CI. **Tested:** the new `scripts/check-loop-map.sh` fails
on main with all four findings. After a `LoopSlotOrder` row was added, the `LoopPerm` row
moved to section 1 (it imports only `Loops`) and the count was set to 31, it passes. The
cite check still passes, and planting a misspelled theorem name in the new row makes it fail.
`scripts/test-check-loop-map.sh` covers 7 cases: complete, missing row, duplicate row,
stale row, wrong count, import order and empty map.

## See it better than it is

A document that claims a count or an order over a directory makes a claim about the whole
set. Check it against the set, not row by row. The question to ask: "What would this gate
say about a file the doc never mentions?" For the cite check, the answer was "nothing".

## Make it how you see it

Done: the row, the move, the count, the gate, its self-test and two CI steps (#1924).
Remaining: none for the map. Other docs that state a count over a directory (for example
verify/README.md, which `check-verify-docs.sh` already checks) need the same kind of check.
