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

## What is left for the macro

1. **Codegen.** In a level of an async region, under `#[psync::par]`, split each chain at its last
   top-level await, and generate `tailed(async { head; Some((bindings,)) }, |(bindings,)| tail)`
   in place of the chain's `maybe_done`.
   - The tail's exits go in the chain's slots, as Phase II's synchronous jobs record them. The
     re-raises after the join are unchanged.
   - A chain whose last await is inside a loop or a branch has no tail. It stays a plain branch,
     so the join must accept both kinds.
2. **Report.** Add a `tails on threads: N` line to the region's report, and give the trace and
   plan a job per tail (`job_at`), so P5 (plan equals run) covers the new schedule.
3. **Cost.** Phase II's adaptive rule (time the first tail, then hand off only if
   `elapsed × remaining > K × handoff`) carries over, using the first tail of each poll.
4. **Audit.** Look for async functions with CPU work after their awaits, such as parsing and
   hashing what was fetched. The 35-repository audit's region lists can find candidates.
