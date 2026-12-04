# Learnings

What building psync taught us: each item is a mistake we made or nearly made, the rule that
prevents it, and where that rule now lives. Newest first.

## A wasted read is garbage, not work

**What happened.** When an early exit fired, the join still awaited reads started ahead of it.
Their results were never used. In one audited function this cost about 100 ms.

**Rule.** Once the first exit in program order is decided, the work after it is unobservable.
A chain that only reads and lies wholly after the exit is dropped. Writes still run to their end:
dropping half a write is a separate question, and `speculate` makes the programmer answer it.

**Where.** `schedule::cuts`, `MaybeDone::cut`, `tests/exit_cuts.rs`, and the book's
"A lost bet is dropped" (branch `claude/psync-exit-drops`, awaiting merge).

## Trust a path only if it is exactly ours

**What happened.** The effect finder trusted any call path with a leading `::` or a `__private`
segment as psync's own generated code. So `::std::fs::write(..)` or another crate's
`__private` helper added no effect at all.

**Rule.** Recognise only psync's exact paths (`{crate}::__private::join_all_bounded_caught`), and
keep a test with an impostor for each loophole.

**Where.** `Config::is_join`, and the three impostor tests in `psync-graph/src/lib.rs` (branch `claude/psync-loop-join`, awaiting merge).

## A name is a guess; say which guesses were made

**What happened.** `connect` was a read verb. A database connection may create a session, so
psync overlapped it with writes. An unnamed helper used to be a read. That made five audited
functions look faster than was safe.

**Rule.**
- A call with no verb in its name is an ordered write.
- A call whose verb is a guess is listed in the report.
- Every effect decided by a spec says where the spec came from: first use, remembered,
  `psync.toml`, shipped, or the function's `effects(..)`.

**Where.** `effects.rs` verb tables and `push_declared` (the latter on `claude/psync-spec-provenance`), and the report's `spec:` notes.

## Check effects against a run, not only against the code

**What happened.** An effect list can look right and still miss a call.

**Rule.** The graph suite's simulated services log every call they receive. The run checks that
each one is covered by psync's effect list, and CI fails if any is not.

**Where.** `psync-graph/src/touches.rs` and `examples/graph_suite/runtime.rs` (branch `claude/psync-effects-log`, awaiting merge).

## Book reports are tests

**What happened.** Reports quoted in the book drifted from what psync prints.

**Rule.** Every report the book shows after a code block is regenerated and compared in CI.
A change to what psync prints changes the book in the same commit.

**Where.** `scripts/check-book-examples.py`, `scripts/theorems.py --check`, and
`scripts/check-book-links.py`.

## Engineering habits

- **Run a surprising result twice before believing it.** That goes for a failure as well as a
  speed-up.
- **Give each worktree its own `CARGO_TARGET_DIR`.** A shared one silently runs the other
  branch's `psync-expand`.
- **Cap memory on heavy builds** with `systemd-run --user --scope -p MemoryMax=..`. The machine
  is shared; one runaway build can take it down.
- **Test a soundness rule by breaking it.** Delete or weaken the rule on purpose and confirm that
  a test fails. A test that passes under the old rule proves nothing.
