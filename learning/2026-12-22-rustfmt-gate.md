# Formatting drift had no gate (Sarasvati #1842)

## See it how it is
At main 5fd5847, `cargo fmt --all --check` found 4 hunks (`psync-graph/src/tests.rs`,
`psync-graph/tests/book_answers.rs`) and `cargo fmt --check` in `psync-check` found 6
(`driver/analysis.rs`, `driver/validate.rs`, `tests/fixture.rs`). CI had no formatting step, so
#1805 noticed the drift and left it alone. Fix: one rustfmt pass, and a first CI step
`cargo fmt --all --check && cargo fmt --check --manifest-path psync-check/Cargo.toml`. The
contributor testing chapter explains it, and `scripts/check-test-docs.py` holds that quote to CI.

**Tested:** both commands exit 0 after the pass; a planted `fn  planted ( ) { }` in
`psync-check/src/driver/validate.rs` and, separately, in `psync-graph/src/tests.rs` makes the
gate exit 1. `check-test-docs.py`: 4 quotes match. Formatting changes no tokens, so behaviour
tests were not rerun locally; CI runs them on the exact head.

## See it better than it is
A drift noticed and recorded as "CI doesn't gate it" is a missing gate, not a fact to note.
The `psync-check` half runs from the repository root, because its pinned nightly is installed
with the `minimal` profile, which has no `rustfmt`.

## Make it how you see it
- Done here: the gate and the chapter section.
- When a later pass notes "CI does not check X", file the gate on the board in the same pass.
