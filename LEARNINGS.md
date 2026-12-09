# Learnings

What building psync taught us: each item is a mistake we made or nearly made, the rule that
prevents it, and where that rule now lives. Newest first.

## A resolved call still needs an effect summary

**What to distinguish.** MIR (Mid-level Intermediate Representation) represents a function as
basic blocks: sequences of statements ending in a terminator that transfers control, such as
a call or a return. Unlike the tokens a procedural macro receives, it exposes typed callees. For example, a helper named
`stamp` can call `std::fs::write`; the name `stamp` alone does not reveal that write.

**Rule.** Use MIR to find calls, then use summaries to describe their effects. A summary must
cover every effect its function may have; unavailable bodies and unresolved calls cannot be
treated as effect-free. Resolving a call does not establish that two remote requests commute:
that still needs an explicit specification of the service's behavior. Two requests commute
when either order leaves the same server state and gives each request the same response. A
read may update a counter and still commute with another read; a request that observes the
counter can make the order visible. The world proof assumes a sound specification for the
server model; it does not prove that a deployed service follows that model.

**Where.** Start with [From MIR to summaries across crates](book/src/internals/compiler.md)
for the `stamp` example, summary fields and over-approximation requirement. The
[`psync-driver` callback](psync-check/src/bin/psync-driver.rs) runs the analyzer after compiler
analysis; [the analyzer](psync-check/src/driver/analysis.rs) queries `optimized_mir` and examines
call terminators. In the graph suite, [touches.rs](psync-graph/src/touches.rs) compares logged
service and file accesses with the effects at their source lines; its tests include mismatched
read/write kinds and uncovered calls. The [runtime stubs](examples/graph_suite/runtime.rs) show
what gets logged. The checked invariant is `logged accesses ⊆ listed effects`: every logged
access must be allowed by the effect list. The stubs supply the access kind and target; the
checker does not discover hidden server mutations. A passing run means only that this run's
logged footprint was covered. It cannot prove that an unexecuted branch, another input, or a production service has the same
behavior. Static safety still relies on complete effect summaries and on the modeled world
matching the service. See [world specifications](book/src/safety/world.md) for those assumptions.

## A check that lands after a branch was cut does not check that branch

**What happened.** The theorem check (every Lean theorem named in the book) joined CI in one
pull request. Two other pull requests, cut before it, added 46 theorems. Their own CI never ran
the check, they merged green, and main went red.

**Rule.** Before a stacked or long-lived branch merges, rebase it on the current main and run CI's
steps as main has them, not as the branch has them. A new CI step is followed by a run of it over
every open branch.

**Where.** The checks in `.github/workflows/rust.yml`; the fix for the 46 is branch
`claude/psync-proved-charon` (awaiting merge).

## Prove a new order by reducing it to one already proved

**What happened.** Streamed rests, and then rests on threads, each run a loop in a new order. A
proof from scratch for each would have needed its own premises, and its own certificate check.
Instead each new order is turned into the one before: an execution with interleaved rests into one
with rests one by one (`pexec_sexec`), and that into every prefix then every rest
(`sexec_correct`). The existing certificate then covers it from the same premises. Only the order
that truly needs more gets a new premise (`rr`, the rests of two items), and a counterexample
shows that premise is needed (`par_needs_rr`).

**Rule.** A new schedule comes with a reduction to a proved one, and every premise it adds comes
with a counterexample that fails without it. A new premise is checked by `psync-cert` only for
the code that needs it.

**Where.** `verify/StreamRegion.lean`, `verify/ParRests.lean`, and `checkParRests` in
`verify/LoopCert.lean` (branches `claude/psync-streamed-rests` and `claude/psync-loop-rests-par`,
awaiting merge).

## Let the compiler check what it can

**What happened.** Running a loop's rests on threads needs two items' rests not to share a
mutable local. psync's own analysis could miss a local reached through a helper. Generating one
`Fn + Sync` closure for every item's rest, instead of one closure per item, makes the borrow
checker refuse such a rest: a shared `&mut` cannot be captured by an `Fn` that runs on several
threads.

**Rule.** When a condition can be stated as a type, generate code whose types state it, and let a
compile error be the refusal. psync's analysis then explains the common case in `explain`,
without having to be complete.

**Where.** `par_rests` in `src/graph_rt.rs` (branch `claude/psync-loop-rests-par`, awaiting merge).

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
`scripts/charon/README.md`.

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
reference.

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
Their results were never used. Sarasvati board item #208 records 106 ms of wasted leaf-search
time found via Quickwit under the resync baseline. That is a reported audit result, not a
system-wide latency reduction. The separate Qdrant finding
[`dba-07`](https://github.com/qdrant/qdrant/blob/222b2e44ab1c3f17e8246396ead6558e45041df7/lib/collection/src/shards/local_shard/query.rs#L68-L102)
describes a barrier that
waits for every root query plan's leaf searches before any plan can resolve; it does not support
attributing the 106 ms measurement to Qdrant.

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

**Where.** `psync-graph/src/touches.rs` and `examples/graph_suite/runtime.rs`.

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
- **Test the commit, not the working tree.** Export it (`git archive HEAD | tar -x -C dir`) and
  build there. Twice in one day a commit differed from the tested tree: an old file still in it
  after a move, and a commit that was only a rename because `git add` had failed on one path and
  staged nothing. Read `git show --stat HEAD` before pushing; a split that changes 0 lines is
  not a split.
- **Moving code breaks every open branch that edits it.** Git merges a modified file into a
  renamed one, but not into the three files it was split into. Before moving code, simulate the
  whole merge order (`git merge-tree --write-tree`, chained); after it, merge the branches that
  edit the moved code into the move and apply their hunks where the code now lives. Then compare
  what changed, not what is: the lines the merge adds and removes must equal what the branch
  does to the original file.
- **Stage by name.** `git add -A dir` also takes files that are untracked on purpose (the
  fixtures' `Cargo.lock`). Name the paths, then read `git status` before committing.
- **A new check reads old fixtures too.** The *thread* check, written for a new fixture, also
  warned on `nested`, a fixture that had passed for weeks: its second `enter` bumped a pool
  thread's `thread_local!`. Before calling a new finding on old code a false positive, work out
  what the code does on threads. Here it was a real bug that the older ordering warning had
  named for the wrong reason.
- **Read the toolchain file before blaming the code.** `cargo check` on `psync-check` reported
  dozens of rustc API errors: system cargo had ignored `rust-toolchain.toml`. Put the pinned
  nightly's `bin` first on `PATH` (no rustup proxy here), then build.
- **A new region in a certified file changes `verify/`.** A test added to `tests/sync.rs` gave
  psync-cert one more region: `verify/facts.tsv` went stale (CI fails), and regenerating it
  renumbered every later certificate, which the Charon suites name by number. Run
  `scripts/cert-facts.sh` and `scripts/certify.sh` before pushing any change to a file the
  certificates list; a test that only shows a hazard belongs in a file they do not list.
