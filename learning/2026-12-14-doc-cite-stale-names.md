# Doc cites that name files or stale paths fail the cite gate

## See it how it is
`scripts/check-doc-lean-cites.sh` failed with six errors at 95e81be and 40a721f (found during #1619).
The docs named a Lean file or a theorem that is not a declaration, or pointed at a path that no longer exists:
- `handoff/panini/LoopPipe.lean` (a scratch path); the real file is `verify/LoopPipe.lean`.
- `LoopPerm`, `poll`: file or namespace names, not declarations. `poll` had no declaration at all.
- `s_0` and `LoopLane` sat on lines that name a `.lean` file, so the heuristic checked them.

I thought of these as prose words. The checker reads them as identifiers that must be declared.

## See it better than it is
Name the declaration (`pollStep_sim`, `poll_final`) or the file (`LoopPerm.lean`) in every cell that
mentions a `.lean` file. Do this when the row is written, not when the gate fails. Also run the gate
before each commit that touches `docs/research`.

## Make it how you see it
- Run `scripts/check-doc-lean-cites.sh` in the pre-commit checklist for docs changes (next pass in psync).
- When a file is renamed or moved, grep the docs for the old path in the same commit.
