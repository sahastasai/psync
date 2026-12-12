# Phase II in async code: CPU tails on threads

**The problem.** The join `#[psync::graph]` generates for an async function polls its chains in
one task. Their I/O overlaps, but the CPU work each chain does after its I/O runs one chain at a
time, on one core ([Patterns and pitfalls](../../book/src/guide/patterns.md), and "Still open" in
[The executor](../../book/src/guide/executor.md)).

**Why not spawn the chains.** A chain borrows from the function's frame, so it is not `'static`
and cannot go to `MultiExecutor::spawn` or `tokio::spawn`. A "scoped task" that polls a borrowing
future on another thread and returns `Pending` meanwhile is unsound: the caller may leak the
join's future with `mem::forget`, end the borrow, and leave the worker reading a dead frame. No
`Drop` impl prevents that, because a leaked future is never dropped.

## The design: run the tails that are ready, together, inside the poll

Split each chain at its last await:

- the **head** is the chain up to and including its last await, an `async` block returning
  `Option<X>`. `None` means it stopped at a recorded exit;
- the **tail** is the synchronous rest, a closure `FnOnce(X) -> R`.

The join polls the heads as before. On each poll, the tails whose heads finished **during that
poll** run together with `par_run`, the first on the polling thread and the rest on Phase II's
pool. The poll returns only after all of them have finished.

The runtime piece is `src/tails.rs`: `tailed(head, tail)`, `join_tailed(&mut [..])` and
`Tailed::take`.

### Sound

`par_run` returns only when every job it was given has finished. A tail's borrows therefore end
before the poll that lent them returns. Leaking the join's future afterwards leaves no worker
holding them.

The values a head hands to its tail must be `Send`, and so must the tail and its result. The head
itself never leaves the polling task, so it may hold `Rc` or `RefCell` across its awaits. The test
`a_head_may_hold_what_is_not_send` checks that.

### Never slower than one task, apart from the handoff

One task runs a chain's tail during the same poll in which that chain's head finished, and the
tails of one poll run one after another. `join_tailed` runs the same tails in the same poll, side
by side.

A tail whose head finished early is not held back for a late head. It runs in its own poll, while
the late head's I/O is still pending, exactly as it would in one task.

The alternative, waiting until every head has finished, is wrong. Take two chains:

| Chain | Head | Tail |
|---|---|---|
| A | 1 ms of I/O | 10 ms of CPU |
| B | 10 ms of I/O | 1 ms of CPU |

One task finishes in about 11 ms. Waiting for both heads first takes about 20 ms. The test
`an_early_tail_runs_while_a_later_head_waits` pins this down: it deadlocks for two seconds and
then fails if a tail is held back.

The extra cost is the pool handoff, about 10 µs per tail after the first (see the Phase II design
chapter). Generated code should therefore use `join_tailed` only where Phase II already allows CPU
work on threads: under `#[psync::par]`.

### Correct, by the same argument as Phase II

The tails of one poll belong to different chains, and psync has already proved those chains
independent. Moving them to threads adds exactly Phase II's three hazards, with Phase II's
answers:

- `Send`: a compile error, fixed with `#[psync::seq]`;
- thread-locals: the *thread* effect, given by compiler facts;
- panics: catch each one and replay it in program order.

No new proof obligation arises: the order among a level's independent chains was already free.

## Measured

Release build, development machine. Each tail spins for 20 ms, and each head is ready at once.
The test is `tails::tests::measure`, which is ignored by default.

| Tails | One task | `join_tailed` |
|---|---|---|
| 2 | 40.0 ms | 20.3 ms |
| 4 | 80.0 ms | 20.3 ms |
| 8 | 160.0 ms | 20.7 ms |

The spin is bounded by time, so these numbers measure overlap, not throughput under contention.

## What the macro generates (built)

- **Classifier:** in async code, a statement marked `#[psync::par]` that does not await may join
  a chain, as a blocking statement does in synchronous code. `explain` shows it as `[par]`.
- **Codegen:** a chain is split at its last real await when its tail holds such a statement,
  its level has other chains, it has no gate, and its tail uses no `#[psync::fresh]` binding.
  - The head is the usual `maybe_done_at(async { .. })`.
  - The tail is a closure that `tailed` runs on what the head returned. It skips itself when the
    head stopped at an exit.
  - Slots and progress count the chain's members from its start, so takes, re-raises and panic
    replay are unchanged. The join calls `poll_tailed`.
- **`cargo psync check`:** a `tailed` call ties the tail closure to its head's job.
  - P5 reads the chain's statements from both bodies.
  - The conflict check summarizes the tail's effects with the chain's.
  - The fixture `stash_same_tails` has two tails writing one file through a helper. The check
    must report it as a conflict.

- **Trace (P5 at run time):** a tail runs as its head's job (`tailed` takes the key
  `maybe_done_at` just created, and `poll_tailed` hands the keys to `par_run_keyed`), so the run
  is compared with the plan as one chain. Before this, the trace saw the tails as a second join
  (`ran 0|2;1|3 but the plan is 0,1|2,3`). The test is `tails_on_threads_are_compared` in
  `tests/trace.rs`.

- **Cost:** each split chain has a `static TailCost`, a moving average of its tail's run
  times. A poll's ready tails go to threads only when what that saves, all but the longest,
  exceeds `K = 10` handoffs of 10 µs per extra tail; otherwise they run one after another on
  the polling thread. A tail not timed yet goes to a thread, as its mark asks. Timing the first
  tail before handing out the rest, as Phase II's loops plan to, would give up the overlap
  when two tails are ready. Tests: `threads_only_when_they_save_more_than_their_handoffs`,
  `cheap_tails_stay_on_the_polling_thread_once_timed`.

## Audit: where would this pay? (2026-12-05)

`scripts/audit/cpu_tails_scan.py` scans for async functions with at least two awaited `let`
bindings at the top level of their body. Each binding must feed a later statement that calls
something CPU-heavy: deserialize, parse, decode or decompress, hash or digest, sort, render,
verify. It ran over the 13 audit repositories checked out here: atuin, binstall, datafusion,
delta, iggy, kube, loco, matrix, mise, opendal, rustic, sqlx and tauri.

It found 21 functions. None is a real opportunity:

- **Tests (10).** atuin (2), datafusion (1), matrix (5), mise (1) and opendal (1).
- **Dependent or ordered chains (7).** Each step uses the result or the session of the one
  before, or must stay in order:
  - mise's `pull_base_image` (one `&mut session`) and `update_mise_shim`;
  - mise's `install`, `upgrade` and `apply_prune_plan`, which check, act, then check again (the
    scan matched "verify" in an error message);
  - kube's `request_events` and binstall's `fetch_crate_matched`.
- **CPU work after the join, not in a tail (3).** mise's `generate`, `generate_windows` and
  `wrap_with_bootstrap` fetch a script and its signature independently, which psync already
  overlaps. Their one CPU step, `minisign::verify`, needs both, so it runs after the join.
- **Trivial CPU work (1).** iggy's `get_runtime_stats` has two independent fetches, but the work
  after them is parsing version strings: microseconds, which the cost rule keeps on the polling
  thread.

So in these repositories, the shape this feature parallelizes, independent fetches each followed
by heavy CPU work, does not occur at the top level of a function. The scan has limits:

- it sees only top-level statements and a fixed list of verbs;
- it does not see CPU work hidden in a helper with another name.

The likelier place is a loop. The rest of a prefetched loop runs on the polling task item by
item, and in an audit loop that rest is often a parse of what the prefix fetched.

### Loops

`scripts/audit/cpu_loop_rest_scan.py` scans `for` loops in non-test async functions. It looks
for a loop body that binds an awaited value and later feeds it to CPU-heavy work outside any
await. Over the same 13 repositories it finds 11 loops. One is a real candidate:

- **loco's `dump_tables`** (`src/db/introspect.rs`).
  - **Per table:** two queries on a shared `&DatabaseConnection`, then CPU work: every row is
    decoded column by column through a chain of `try_get` fallbacks, and the result is
    serialized with `serde_yaml::to_string`.
  - **Its writes are separate:** it writes `{table}.yaml`, a different file for each table.
  - **What psync does today:** psync's prefetch would overlap the queries, but the decoding and
    serializing of each table would still run one table at a time on the polling task. Spreading
    those rests over threads is the missing piece. A large table is decoded in milliseconds.
  - **What psync must still prove:**
    - that the file names are distinct, since they come from a list of table names;
    - that `create_dir_all(to)`, repeated in every iteration, is idempotent.

The other 10 keep state across iterations, so their rests must stay in order:

- **mise's `pull_artifact`:** one `&mut session`, and later layers overwrite earlier ones in
  `dest`.
- **Accumulators:** atuin's projection feeds an `Xxh3` digest in order. mise's
  `resolve_lock_info` and opendal's azblob batch push into one list.
- **matrix:** `backup_keys` fills shared `BTreeMap`s, and `save_inbound_group_sessions` writes
  under one lock.
- **opendal walks a sequence:** `ensure_dir_exists` (twice) creates a path's directories in
  order, `write_chunked` uploads chunks in order, and `wait_until_complete` is a polling loop.

I read the loco, mise, matrix and atuin loops. I classified the opendal ones from the matched
statement and the function's name.

## Design: CPU in prefetched loops (next)

Today a prefetched loop awaits **every** item's prefix (`join_all_bounded_caught`), then runs
the rests one by one. Its time is therefore I/O plus CPU: in `dump_tables`, every query first,
then every decode. Two steps follow, the first needing no threads.

**Step 1: stream the rests (built: `#[psync::stream]`).** Run item *i*'s rest as soon as the
prefixes of items 0..=*i* have finished, on the polling task, while later prefixes' I/O is still in
flight. That takes about max(I/O, CPU) instead of their sum.

- **Status.** Built on claude/psync-streamed-rests, as an opt-in hint, for loops whose prefix
  writes nothing and whose rest does not await.
- **Proved.**
  - `streamed_correct` (`Streamed.lean`) is the theorem this section asks for below.
  - `stream_correct` (`StreamLane.lean`) makes the streamed loop a member of the family.
  - `LoopRegion.agree_streamed` (`StreamRegion.lean`) gives a loop certificate its meaning for this order, so `psync-cert` certifies streamed loops with the same check.
- **Measured.** With 16 tables and `bound = 4`, 202 ms became 172, 76 became 50, 170 became 163, and 162 became 103.

The plan as written before it was built follows.

- **Sound without a new proof obligation.**
  - The rests stay in item order.
  - Only where later prefixes fall among earlier rests changes. Sequential code runs rest *i*
    before prefix *j* for *i* < *j*. Today psync runs every prefix first.
  - Prefetch is proved by moving each prefix ahead of the earlier rests, which its independence
    allows (`prefetch_correct`). Streaming makes only some of those moves: any order between the
    sequential one and the prefixes-first one is reached by stopping part way.
  - **Checked: the Lean statement is not enough as it stands.** `prefetch_correct` (`Loops.lean`)
    proves only the order `m ++ upTo r n`: the prefixes, interleaved, then every rest. Streaming
    needs a new theorem, `prefetch_streamed_correct`.
    - **Statement:** any list that holds each prefix's operations in order and the rests in item
      order, with rest *i* after the prefixes of items 0..=*i*, runs as `seqLoop p r n`.
    - **Hypotheses:** the same as `prefetch_correct`, `hp` and `h`.
    - **Proof plan:** move each prefix to the front, past the earlier rests, using `h`.
- **Only for rests without awaits.**
  - While a rest awaits, the generated loop does not poll the remaining prefixes. A rest that
    awaits could then make the loop slower than today.
  - Such loops keep today's code, unless the rest is polled together with the remaining prefixes.
- **Changes needed:**
  - `JoinAllBounded` must yield its results in order as they become ready (a `next_in_order`),
    instead of returning them all at the end.
  - The trace's loop checks (`item_at`, `rest_at`) must accept a rest before a later prefix has
    finished.
  - The predictor (`predict.rs`) must change its time model from sum to max.

**Step 2: rests on threads.** Run the rests that are ready in one poll together, with
`par_run`, as the CPU tails above do.

- **The rests must be independent of each other:** no write to carried state, and no effect on
  a resource another item's rest uses, judged with compiler facts.
- **Exits:** a rest that may end the loop (`?`, `return`, `break`) runs ahead of sequential code
  only under `#[psync::speculate]`, as a prefix with writes already must. `dump_tables` is such
  a loop: every step uses `?`, and it writes files.
- **Panics:** each rest's panic is caught and replayed in item order, as `MaybeDone` replays a
  prefix's.

## Still open

1. **Loop rests on threads:** apply the within-the-poll rule to a prefetched loop's rest, one
   item's rest per job. loco's `dump_tables` is the motivating case. The case is clear from
   reading the code, but nothing has been measured yet.
2. **Audit the rest:** run both scans on the other 22 of the 35 audit repositories, which are
   not checked out here.
