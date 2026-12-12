# Runtime support

The generated code calls a few items in `psync::__private` (`src/graph_rt.rs`). They are not a
public API. The macro's output is the only intended caller, and they may change freely. Most of it
uses only `core` and `alloc`. The items for threads need the `std` feature: `par_run` and
`par_rests` (synchronous levels and loop rests), `SyncGate`, the tails (`Tailed`, `join_tailed`),
and file identity (`FileId`, `files_overlap`).

| Item | Used for |
|---|---|
| `maybe_done(future) -> MaybeDone<Pin<Box<F>>>` | one branch of a level's join |
| `MaybeDone::poll_step(cx) -> bool` | poll if still pending; `true` once the output is available |
| `MaybeDone::take()` | take the output (panics if called before completion, which generated code never does) |
| `MaybeDone::cut()`, `take_caught_or(..)` (and `Tailed`'s, for a split chain, with `Tailed::result()` to see whether it exited) | drop a chain that only reads once a chain wholly before it has exited or panicked, and give its output as empty slots (see [A lost bet is dropped](../guide/exits.md#a-lost-bet-is-dropped)) |
| `join_all_bounded(iter, bound)` | a prefetched loop: run at most `bound` futures, outputs in input order |
| `over(&iter, f)` | type the async closure's parameter from the iterator |
| `maybe_done_at::<LEVEL, ORDER, LAST, EXITS, EXIT_AT, SPEC, INDEP, _>`, `job_at::<..>` (synchronous jobs), `over_at::<LOOP, TERMINATES, SPEC, INDEP, ..>` | what generated code calls: the same helpers, tagged with the macro's assumptions for [`cargo psync check`](../safety/check.md); free at run time |
| `Branch`, `Rethrow`, `ResultResidual`, `OptionResidual` | record `?` and replay it through the caller's `?` |
| `Vec` | re-exported so generated code can name `alloc::vec::Vec` |
| `tick(&counter, every) -> bool`, `yield_now()` | `yield_every = N`: count a loop's iterations in a counter static to that loop, and yield to the executor on every Nth |
| `Gate`, `SyncGate` and their openers | a [gate](./schedule.md#paths-compared-at-run-time): a chain waits for another of its level when their targets overlap. `SyncGate` blocks a thread and opens on drop, so a panic opens it too |
| `gated_by::<ON, PAIRS>()` | in a gated chain: which chain it waits on, and how many pairs the condition compares (at least one), for `cargo psync check`; free at run time |
| `files_overlap`, `FileId`, `urls_overlap`, `keys_overlap`, `Key`, `ItemTarget` | the comparisons a gate's condition and a loop's per-item check make: files by identity, URLs by path, keys by text |
| `par_run`, `job_at`, `resume` | synchronous levels: run the jobs on threads, and replay a caught panic in program order |
| `profile_start`, `profile_end` | `#[psync::graph(profile)]`: time each awaiting statement, for `psync-predict` |

## Definitions

- A **join** is a future that is done when all of its branches are. **`MaybeDone`** holds one
  branch: the future while it runs, then its output until the join takes it.
- To **poll** a future is to ask it to make progress. It returns `Ready` with the output, or
  `Pending` after arranging to be woken.
- A **bound** caps how many of a loop's items run at once.

## `MaybeDone`

Each branch is boxed with `Box::pin`. That lets the join poll it through `Pin::new` without unsafe
pin projection. It costs one allocation per branch per level, which is small next to an I/O
round trip. A version without allocation would need pin projection in generated code.

## `join_all_bounded`

```rust,ignore
pub struct JoinAllBounded<I: Iterator> where I::Item: Future {
    iter: Option<Box<I>>,
    active: Vec<(usize, Pin<Box<I::Item>>)>,
    results: Vec<Option<<I::Item as Future>::Output>>,
    bound: usize,
}
```

On each poll it:

1. starts new items while fewer than `bound` are active, so a freed slot is refilled at once;
2. polls every active future, and stores finished outputs at their input index;
3. returns all outputs, in input order, when the iterator is exhausted and nothing is active;
4. returns `Pending` if nothing finished during this pass. Nothing new can start until a wake.

It does not stop early on errors. Errors are values recorded in exit slots, and the loop body
replays them in order. Every item's future is therefore run to completion. This is the speculation
described in [Loops](../guide/loops.md).

Generated async code names `core` or `#krate::__private`, so it compiles in `no_std` crates that
have `alloc` (the RP2350 build is one). Fission's first loop collects into the re-exported `Vec`.
Three pieces name `std`, and each is generated only for code that already needs it: the
comparison of file paths at run time (`std::path`, for a function that uses `std::fs` or
`tokio::fs`), the per-item file check of a loop (`std::collections::HashMap` and `std::path`), and
the replay of a panic in synchronous `#[psync::par]` code (`std::panic::resume_unwind`, which
needs threads).

## Exercise

A prefetched loop runs four items with `bound = 2`. Item 0 takes 3T, and items 1, 2 and 3 take
T each. Item 1 fails. How long does the join take, in what order are the outputs, and do items 2
and 3 still run? How long would it take if the join started items in batches of two?

<details>
<summary>Answer</summary>

3T. Item 0 holds one slot the whole time, and items 1, 2 and 3 take turns in the other, each
starting in the same poll in which the one before it finishes. The outputs come back in input
order, `[Ok(0), Err("one"), Ok(2), Ok(3)]`, and items 2 and 3 do run: an error is a value, which
the loop body replays in order afterwards. Batches of two would take 4T: (3T, T), then (T, T).
Test `book_bounded_join_refills_slots` in `tests/graph.rs`.

</details>

## What you can now decide yourself

- Whether generated code fits a `no_std` target: it does with `alloc`, unless the function uses
  files, per-item file checks or synchronous `#[psync::par]` code.
- What a run-time gate costs: an atomic flag and a waker, plus the comparisons of its pairs.
- Why a prefetched loop runs every item to completion after an error: errors are values,
  replayed in order.

## The crate's files

The table above is `src/graph_rt.rs`. The rest of `src/` is the executors and what the other
features add:

| File | What it holds |
|---|---|
| `lib.rs` | the public API: re-exports, `in_flight_beyond_first`, the RP2350 heap |
| `executor.rs` | `Executor`: one thread, tasks by priority ([The executor](../guide/executor.md)) |
| `multi.rs` (`std`) | `MultiExecutor`: worker threads, priorities, fairness |
| `task.rs` | a scheduled future, and `TaskHandle`, which changes its priority and wakes it |
| `pool.rs` | `Pool`, the ready queue, and `DefaultPool` |
| `park.rs`, `os.rs` | `Park`, how an idle executor sleeps: WFE/SEV on the RP2350, a spin elsewhere |
| `future.rs` | the boxed future types, and `yield_now` |
| `par.rs` (`std`) | Phase II: a level of synchronous chains on threads (`par_run`) |
| `tails.rs` (`std`) | Phase II in async code: a chain's synchronous tail on a thread |
| `files.rs` (`std`) | file identity for `owned_files`: what the operating system says is one file |
| `snapshot.rs` | `Versioned`, `Kv`, `Snapshot`: for `#[psync::graph(snapshot(kv))]`, a region's calls read at one snapshot and committed at one moment ([The shared world](../safety/shared-world.md)) |
| `profile.rs` | traces from `#[psync::graph(profile)]`, for `psync-predict` |
| `trace.rs` (`trace`) | plan = run: which statements ran, in which job and join |

## Where to start reading

- Robert Halstead, *Multilisp: a language for concurrent symbolic computation*, ACM TOPLAS, 1985: futures.
- Adam Dunkels, Oliver Schmidt, Thiemo Voigt and Muneeb Ali, *Protothreads: simplifying event-driven programming of memory-constrained embedded systems*, SenSys 2006: cooperative tasks without threads.

Forward from Dunkels et al., papers on *stackless coroutines*. [The literature, mapped](../literature.md#futures-and-async) places this line among the others.
