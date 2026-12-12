# Porting stale CI steps onto main (#539)

## See it how it is
Branch `claude/psync-ci-steps` held seven CI steps that never reached `main`. A rebase would have
replayed a workflow written against an older tree: `examples/graph_suite.rs` is gone, and the
playground check ran under `node`. I re-applied each step by hand on `main` and ran every one
locally first: threaded `--tests --lib` (116 passed), `by_hand`, `cargo doc -D warnings -W
missing_docs` (passes with no doc port), `book-graphs.py --check`, `check-book-files.py`, the
`psync-play` tests, the wasm build and `bun scripts/playground-check.mjs`.

## See it better than it is
The first bun run passed against a wasm file from an earlier build, because the local wasm build
had failed (no `lld`). A check that reads a build artifact proves nothing unless that build
succeeded in the same run.

## Make it how you see it
When porting a gate, run it on the target tree and check the exit status of each step that feeds it.
Locally the wasm build needs `nix-shell -p lld`.
