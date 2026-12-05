# Learnings

What building psync taught us: each item is a mistake we made or nearly made, the rule that
prevents it, and where that rule now lives. Newest first.

## A proof that a wrong spec cannot break is about nothing

**What happened.** Tying loop certificates to compiled code, two generated models proved true for
the wrong reason. One loop's prefix came out empty, because psync had flattened two loops into one
and the cut looked in the wrong body. In another, a bad range split copied the prefix into the
rest. Lean accepted both, because an empty or duplicated model can still have disjoint footprints.

**Rule.** Every generated proof gets a red check: change one spec so the code must be refuted, and
see Lean refute it. A proof that survives its red check is a bug in the generator, not a result.
The generator also refuses what it can see is vacuous: an empty prefix, a prefix inside a nested
loop, and a prefix and rest that share a line.

**Where.** `scripts/charon/suite2lean.py` (`emit_loop`'s guards) and the red checks listed in
`scripts/charon/README.md` (branch `claude/psync-charon-loops`, awaiting merge).

## Model the program psync runs, from psync's own record

**What happened.** The model cut each loop into prefix and rest by source line. But psync moves
code within a line or a statement. It runs an `if`'s condition and awaited work ahead and leaves
the rest of the `if`. In `x += f().await` it runs `f()` ahead and leaves the `+=`. It merges a
loop in a loop into one loop over pairs. A cut by line put work in the wrong half, and Lean rightly
refuted the result.

**Rule.** The tool that rewrites the code records what it did: a hoisted guard's own lines, a
hoisted await's span with columns, and whether a loop was flattened. The model reads that record
and does not guess. Each new field must leave the certificates byte-identical.

**Where.** `psync-cert --index` (`prefix`, `prefix_cols`, `flattened`) and the book's tools
reference (branch `claude/psync-charon-loops`, awaiting merge).

## A footprint cannot see idempotence

**What happened.** A loop that fills a cache (`if !cache.contains_key(&k) { insert(k, io(k).await) }`)
is right when prefetched: with a repeated key, both items insert the same value. Its footprints
still conflict, since one item reads what another writes, and the proof refutes it.

**Rule.** When the reason a schedule is safe is a property of the values (idempotence,
commutativity), it is the programmer's claim. `#[psync::independent]` states it, and the
certificate says the proof does not cover it. A refutation like this is not a reason to weaken
the check.

**Where.** The book's exercises on compiled loop certificates (Certified schedules, exercise 6),
and the l4 row of its table.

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
