# Lean gate toolchain selection (#582)

## See it how it is

`verify/lean-gate.sh` documents that `LEAN_BIN` overrides the pinned toolchain and that a missing
`lake` is refused with exit 2. Only the wrapper contract was tested, so a silent fallback to the
pinned toolchain would pass review. `tests/lean_gates.rs::lean_wrapper_toolchain_selection` adds
five fake-process cases; the pinned fake exits 99 so any fallback is visible, and a refusal must
exit 2 with no lake call and no log. Status: written and rustfmt-checked (tested); the compile/run
and fallback mutant are pending the trs job queued behind the 32 GiB memory cap.

## See it better than it is

Make a fallback observable (a distinct exit code) before writing precedence tests; a fake that
succeeds hides which binary ran.

## Make it how you see it

Remaining: run the test via trs, run the fallback mutant (expect failure), push, mark #582 done.
