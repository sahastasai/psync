# The loops proof map drifted from verify/

## See it how it is

`docs/research/loops-proof-map.md` said "The 28 `verify/Loop*.lean` files ... Each one
imports only files listed above it." **Measured** on main 7b84d57: 31 files and 30 rows.
`LoopSlotOrder.lean` (#1596) had no row. The import claim was also false: `LoopGuard`
(section 3) imports `LoopPerm`, which was listed in section 5. The cite check
(`check-doc-lean-cites.sh`) only checks what the map says. It cannot notice what the map
leaves out, so both errors passed CI. **Tested:** the new `scripts/check-loop-map.sh` fails
on main with all four findings. It passes after three changes: a `LoopSlotOrder` row in
section 5, the count set to 31, and a `(← LoopPerm, §5)` note on the `LoopGuard` row. The
gate accepts a forward import only when the importing row names it. The
cite check still passes, and planting a misspelled theorem name in the new row makes it fail.
`scripts/test-check-loop-map.sh` covers 9 cases: complete, missing row, duplicate row,
stale row, wrong count, import order, a declared forward import, a note that names
a different file, and an empty map.

**Missed (first push, 77fc5a6):** the first fix moved `LoopPerm` to section 1 to make
the import order true. CI's `build` job failed: `tests/loop_runtime_drift.rs` requires every
section-5 row to be pinned in `verify/loop-runtime.sha256`, and every pinned model to have a
section-5 row. The new `LoopSlotOrder` row was not pinned, and the move would have unpinned
`LoopPerm`. I had assumed that the section headings were only for readers. Question that would
have caught it: "which other checks parse this file?" (`rg loops-proof-map` finds the test).
**Tested:** `LoopPerm` is back in section 5, `LoopSlotOrder.lean` is pinned, and the drift test
passes 3/3 through the standalone rustc run.

## See it better than it is

A document that claims a count or an order over a directory makes a claim about the whole
set. Check it against the set, not row by row. The question to ask: "What would this gate
say about a file the doc never mentions?" For the cite check, the answer was "nothing".

## Make it how you see it

Done: the row, the pin, the forward-import note, the count, the gate, its self-test and
two CI steps (#1924). Before reorganising a doc, search the repo for code that parses it.
Remaining: none for the map. Other docs that state a count over a directory (for example
verify/README.md, which `check-verify-docs.sh` already checks) need the same kind of check.
