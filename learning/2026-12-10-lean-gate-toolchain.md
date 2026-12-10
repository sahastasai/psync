# Lean gate toolchain selection (#582)

## See it how it is

`verify/lean-gate.sh` documents that `LEAN_BIN` overrides the pinned toolchain and that a missing
`lake` is refused with exit 2. Only the wrapper contract was tested, so a silent fallback to the
pinned toolchain would pass review. `tests/lean_gates.rs::lean_wrapper_toolchain_selection` adds
five fake-process cases; the pinned fake exits 99 so any fallback is visible, and a refusal must
exit 2 with no lake call and no log. Status (tested): all 4 lean_gates tests pass (trs j261210135735777-2635688-0). A mutant that
ignores LEAN_BIN fails lean_wrapper_toolchain_selection (exit 99 vs 0; trs j261210153153374-3223766-0).

## See it better than it is

Make a fallback observable (a distinct exit code) before writing precedence tests; a fake that
succeeds hides which binary ran.

## Make it how you see it

Remaining: run the test via trs, run the fallback mutant (expect failure), push, mark #582 done.
