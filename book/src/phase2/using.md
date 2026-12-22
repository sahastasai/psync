# Synchronous code

> **Status: prototype.** This chapter describes what works today. The
> [design](./design.md) describes the rest and the reasons behind it.

`#[psync::graph]` also works on an ordinary `fn`. There, the statements that overlap are the ones
that **block**: they wait on the network or a child process. psync runs independent blocking
statements on threads, and keeps results, errors and panics as the sequential code has them. The
analysis, the schedule and the [certificates](../safety/certificates.md) are the ones you know from
async code. Only the way a level runs changes: its chains become jobs on a pool of threads instead
of futures in one task.

## Definitions

- A statement **blocks** when its thread waits on something outside the program: the network, a
  child process, a disk.
- A **job** is one chain of a synchronous level, run as a closure on a thread. The calling thread
  runs the first; psync's own pool runs the others.
- A **worker** is a thread of that pool. It is **parked** while it has no job, so waking it is
  cheaper than creating a thread.
- A panic is **caught** in the job that raised it and **replayed** after the level, in program
  order, as an exit is.

It needs psync's `std` feature:

```toml
[dependencies]
psync = { path = "../psync", default-features = false, features = ["std"] }  # a local checkout, as in Getting started
```

## Which statements block

psync cannot see time, so it has to be told which statements are slow. It recognizes some by
path, when the statement both names the resource and calls a method that waits for it:

- the network: `ureq`, `reqwest::blocking`, `TcpStream` or `UdpSocket`, with `connect`, `call`,
  `send`, `recv` or `read_to_end` (and similar);
- processes: `Command`, with `.output()`, `.status()` or `.wait()`.

Both halves are needed. `Command::new("git")` only builds a command, and `Command::Reply` or clap's
`Command::parse_from` are not processes at all. Calls inside a macro's arguments
(`assert!(cmd.status()?.success())`) never count: psync cannot see a macro's effects, so it must
not move the statement as if it had none.

Everything else needs a hint. Most slow calls in real code go through a helper (`download(url)`,
`repo.infos_index()`), and a helper's name says nothing. Mark such a statement with
`#[psync::par]`:

```rust,ignore
#[psync::graph(calls = write_independent)]
fn three_downloads(log: &Mutex<Vec<&'static str>>) -> (u32, u32, u32) {
    #[psync::par]
    let a = slow(log, "a", 100, 1);
    #[psync::par]
    let b = slow(log, "b", 100, 2);
    #[psync::par]
    let c = slow(log, "c", 100, a + 10);
    (a, b, c)
}
```

```text
  region 0:
    n0: a = slow (log , "a" , 100 ,… [blocks] {write unknown (slow)}
    n1: b = slow (log , "b" , 100 ,… [blocks] {write unknown (slow)}
    n2: c = slow (log , "c" , 100 ,… [blocks] {write unknown (slow)}
    n0 -> n2 (reads `a`)
    level 0: n0->n2 || n1
  unclassified (ordered writes to anything): slow
```

`[blocks]` is the synchronous counterpart of `[await]`. `slow` is unclassified: psync cannot tell
from its name what it does to the world, so it takes it as a write to anything (see the next
section). That is true here: `slow` appends to `log`. But nothing in the function depends on the
log's order, so the calls commute, and `calls = write_independent` says exactly that: unclassified
calls write, and every statement's effects commute with the others'. The schedule is then the one
async code would get: `c` waits for `a`, and `b` runs beside both. The function takes two steps
instead of three. Without the option, the three writes would keep their order.

Two kinds of statement are deliberately *not* recognized as slow:

- **Ordinary method names.** In async code, an awaited `get` is a request. In synchronous code,
  `map.get(k)` is a lookup in memory, so a name never makes a statement blocking. (Names still
  decide *effects*, below.)
- **Files.** `std::fs` calls are recognized as file effects, so they keep their order with
  conflicting ones, but they are not treated as slow. A cached `stat` takes about 2 µs, and handing
  it to a thread costs more than that (see the measurements below). Mark a file statement with
  `#[psync::par]` when you know it is slow, for example on a network file system.

## What a blocking statement does to the world

Effects are found as in async code, with one change: a call does not have to be awaited to be
classified by its verb. In synchronous code, every method chain and free function named by a
verb is a service call. `client.delete(name)` writes `client`, and `client.get(name)` reads it, so
the two keep their order:

```text
  region 0 (unchanged):
    n0: # [psync :: par] client ? [blocks] {write `client` `name` (delete)}
    n1: v = client . get (name) ?? [blocks] {read `client` `name` (get)}
    n0 -> n1 (write `client` `name` (delete) vs read `client` `name` (get))
```

This only ever adds conflicts. A call without a known verb (`len`, `Vec::new`) has no effect and
is not reported, because most calls in synchronous code are computations. A blocking statement
whose calls all lack a verb is reported as **unclassified**, as an unclassified awaited call is,
and is an ordered write to anything:

```text
  unclassified (ordered writes to anything): slow
```

A receiver bound *inside* a statement belongs to that statement. Two downloads that each open
their own socket `s` do not conflict, although both call `s.write_all(..)`.
[Different receivers are different services](../safety/effects.md) is the assumption psync makes
everywhere, and these are different receivers that happen to share a name. Two identical
statements still conflict.

Two blocking statements whose computed paths the tokens cannot tell apart (`fs::read_to_string(src)`
and `fs::write(dst, ..)`) still run side by side: the paths are compared when the function runs,
and the write's thread blocks until the read ends if they are one file
([On threads](../internals/schedule.md#on-threads)). The same holds for computed HTTP URLs and
Redis keys.

## What stays as it was

**Errors.** Every chain records its `?`, `return`, `break` and `continue` instead of performing
them, and they are replayed in program order, exactly as in [Early exits](../guide/exits.md). If a
later statement fails first in time, the earlier one's error still wins:

```rust,ignore
#[psync::par]
let a: u32 = slow(log, "a", 100, Err("first"))?;
#[psync::par]
let b: u32 = slow(log, "b", 10, Err("second"))?;   // fails first, loses
```

**Panics.** A panic on a thread is caught. psync records which statement of the chain raised it,
and replays the panic at that statement's place in program order, with its original payload. An
earlier `Err` therefore still wins over a later panic, as it would in sequential code, and a panic
that does propagate is the one that was raised, not a generic "a scoped thread panicked".

**Writes after a possible exit.** A write is not performed early if an earlier statement may
leave the function, because sequential code would never have performed it. This is the rule that
decides tauri's case below. `#[psync::speculate]` lifts it for one statement.

**Locks.** A `let` that keeps a guard (`.lock()`, `.borrow_mut()`, `.read()` or `.write()` without
arguments) stays where it is, and splits the block, like an awaited lock in async code.

## What threads add: `Send` and `Sync`

A chain that runs on another thread may only borrow what can be shared between threads. If it
cannot, rustc says so, at the attribute:

```rust,ignore
#[psync::graph]
fn not_sync(cell: &std::cell::Cell<u32>, log: &Mutex<Vec<&'static str>>) -> u32 {
    #[psync::par]
    let a = slow(log, "a", 1, cell.get());
    #[psync::par]
    let b = slow(log, "b", 1, 2);
    a + b
}
```

```text
error[E0277]: `Cell<u32>` cannot be shared between threads safely
   --> tests/sync.rs:127:1
    |
127 | #[psync::graph]
    | ^^^^^^^^^^^^^^^ `Cell<u32>` cannot be shared between threads safely
    |
    = note: required for `&Cell<u32>` to implement `Send`
```

As with two `&mut` borrows in async code, this is a compile error, not a race. Mark the statement
`#[psync::seq]`, or share the value in a form that is `Sync`.

One hazard has no type, and the macro cannot see it from tokens: **thread-local state**. A callee
that keeps a cache, a connection or a `tracing` span in a `thread_local!` sees a different one on a
pool thread. `tests/thread_local.rs` shows it: two `#[psync::par]` lookups of a cache filled on the
calling thread, where sequential code finds the value twice, and the lookup that runs on a pool
thread finds the cache empty.

The driver sees it. Every call of a `thread_local!` key's methods, in any crate, gives the
function the *thread* effect (a key marked `#[psync::observed]` does not: it is measured on
purpose). `cargo psync check` warns (`thread`) when a synchronous level runs such a call on a pool
thread, that is, in any job but the first. With the facts (`cargo psync build`), a statement with
the effect keeps its place on the calling thread. Without them, do not mark such calls
`#[psync::par]`.

## How the jobs run

A level of two or more chains becomes one call to `psync::__private::par_run`. The first chain
runs on the calling thread, and the others on a pool of parked worker threads, and the call
returns when all have finished. Because it waits, the jobs may borrow from the function's stack,
as with `std::thread::scope`. Waking a parked worker costs about a tenth of what creating a thread
does (measured in the [design](./design.md#1-which-statements-are-worth-a-thread)). The pool grows
when every worker is busy, so a job that blocks never waits for a worker that is itself waiting.
Past 256 workers, a job runs on the calling thread. That changes when it runs, never what it
computes.

The pool is psync's own, not rayon's. Its jobs block on I/O, and blocking rayon's CPU-sized pool
would stall every other user of rayon in the process.

## In async code: CPU work after the I/O

In an async function, the join of a level polls its chains in one task. Their I/O overlaps, but
the CPU work each chain does once its I/O is done runs one chain at a time. Mark that work
`#[psync::par]`, as you would mark a blocking statement here:

```rust,ignore
#[psync::graph]
async fn index_both(api: &Api) -> Result<(Index, Index), Error> {
    let a = api.get("a").await?;
    #[psync::par]
    let ia = parse_and_index(&a); // 30 ms of CPU
    let b = api.get("b").await?;
    #[psync::par]
    let ib = parse_and_index(&b);
    Ok((ia, ib))
}
```

```text
region 0:
  n0: a = get()? [await] {read `api` "a" (get)}
  n1: ia = parse_and_index (& a) [par]
  n2: b = get()? [await] {read `api` "b" (get)}
  n3: ib = parse_and_index (& b) [par]
  n0 -> n1 (reads `a`)
  n2 -> n3 (reads `b`)
  level 0: n0->n1 || n2->n3
  relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

`[par]` marks the CPU work. The schedule is `level 0: n0->n1 || n2->n3`. Each chain is now split at its last await into
a **head**, the async part, and a **tail**, the statements marked `#[psync::par]` after it. On
each poll, the join polls every head. The tails whose heads finished during that poll then run
together through `par_run`, before the poll returns. When both fetches finish in the same poll,
the two `parse_and_index` calls run side by side, taking 30 ms in place of 60.

It changes no result. A tail is part of its chain, and the chains of a level are independent of
each other, so tails running side by side are one more interleaving of the level's chains, and
`level_correct` ([What we proved](../safety/proved.md#schedules-in-memory-schedulelean)) covers every
interleaving.

Three properties follow from running the tails inside the poll:

- **The tails may borrow.** `par_run` returns only when every tail has finished, so no borrow
  outlives the poll that lent it, even if the caller leaks the function's future with
  `mem::forget`. That is why the chains are not spawned as tasks: a spawned chain would need
  `'static` data.
- **It is never slower than one task, apart from the handoff.** A tail whose head finishes early
  runs in that poll, while the other head's I/O is still pending, as it would in one task. Each
  tail after the first costs about 10 µs to hand to a thread. So tails run on threads only when
  you mark them, and only while they are worth it: each split chain remembers how long its tail
  took recently. When the tails ready in one poll would save less than ten handoffs, all but the
  longest, they run one after another on the polling thread instead. A tail not timed yet goes
  to a thread, as marked.
- **Only the tail crosses threads.** The head stays in the task, so it may hold an `Rc` or a
  `RefCell` borrow across its awaits. What it hands to the tail, the tail itself and its result
  must be `Send`. If one is not, rustc rejects the generated code; remove the mark or use
  `#[psync::seq]`.

Errors and panics keep their order. A head that stops at `?` skips its own tail, and its error is
returned as sequential code would return it. A panic in a tail is caught and replayed at its
statement, in program order. A later chain that only reads is
[dropped](../guide/exits.md#a-lost-bet-is-dropped) once an earlier chain exits, split or not: while
its head is pending, the head is dropped and its tail never runs.

A chain is split only when it is in a level with other chains, has no gate, and its tail uses no
`#[psync::fresh]` binding. Splitting needs psync's `std` feature. How often it pays is still open. In the 13 audit repositories
checked so far, no async function has two independent fetches each followed by heavy CPU work at
its top level: the candidates were tests, dependent chains, or CPU work that needs both results.
The rest of a prefetched loop is the likelier place. The design and its measurements
are in `docs/research/2026-12-05-phase2-cpu-tails.md`, and the tests are `async_tails` in
`tests/multi.rs`.

## Measurements

`examples/phase2.rs` rebuilds three of the audit's synchronous findings over real sockets and
files, written the way the projects write them. tauri calls a `download(url)` helper, and rustic
calls methods on a repository (`repo.list_files()`, `repo.read_index()`). A local server delays
every response by 50 ms, standing in for a remote backend. Each figure is the median of 21 runs
(2,001 for the microsecond rows), on a 32-thread machine that other jobs were also using (load
average about 50):

| Shape | Sequential | psync | Speedup |
|---|---|---|---|
| tauri `prepare_tools`: three downloads, then three writes | 152.1 ms | 51.0 ms | 2.98× |
| rustic `repoinfo`: list the repository, read its index | 101.1 ms | 50.5 ms | 2.00× |
| tauri `prepare_tools` **as written**: three `if !exists { download; write }` | 152.0 ms | 152.1 ms | 1.00× |
| the same, later `if`s marked `#[psync::speculate]` | 152.3 ms | 51.0 ms | 2.99× |
| two cached `stat`s marked `#[psync::par]` (a miss) | 3.6 µs | 13.5 µs | 0.26× |
| `par_run` with two empty jobs | | 12–21 µs | |

The machine's load shows in the parallel versions, which need six threads to run at once (three
jobs, and the server's three). Across eight runs, the first row's psync median ranged from 51 ms
to 138 ms (1.1× to 3.0×), while the sequential medians stayed at 152 ms. Most runs gave the
figures above. One early run also measured 488 ms for a sequential median, which no later run
repeated.

The rows that do not speed up are the interesting ones:

- **tauri as written: 1.00×, and correct.** Each `if` downloads a tool and writes it. If the first
  download fails, the function returns, and sequential code never writes the second file. psync
  keeps that: `n0 -> n1 (may exit before fs::write runs)`. A complete file in a tool cache is
  harmless, so here the right answer is to say so with `#[psync::speculate]`, which gives 2.99×.
  Building these rows also turned up two false edges and one missing one, all now fixed:
  - The targets `format!("{dir}/AppRun")` and `format!("{dir}/linuxdeploy")` used to conflict,
    because psync kept only the text before the first `{`. They are now compared piece by piece
    ([When two effects conflict](../safety/effects.md#when-two-effects-conflict)), in async code
    too.
  - `let data: u32 = ..` inside a block was read as an assignment to `u32`, in async code too.
  - The first prototype gave synchronous method calls no effects, so a `#[psync::par]` delete
    and get of one name would have overlapped. Verbs now classify synchronous calls (above).
- **Cached `stat`s: 0.26×.** A thread costs more than a cached `stat`. That is why file statements
  are not treated as slow by default, and why the design calls for an adaptive loop that times the
  first item before handing out the rest.

## Checked by the compiler

Each job of a synchronous level is wrapped in `job_at::<LEVEL, ORDER, LAST, EXITS, EXIT_AT, SPEC, INDEP, _>(|| ..)`,
which returns the closure unchanged. It is the marker `maybe_done_at` is for a future, so
[`cargo psync check`](../safety/check.md) checks synchronous levels as it checks async ones. Before
this marker, synchronous rewrites were not checked at all. Two differences:
- the cancellation note does not apply, because a synchronous call cannot be dropped halfway;
- with per-argument effects, a helper that writes the path it is given, such as
  `stash("a.json", ..)` next to `stash("b.json", ..)`, is checked per file.

`psync-check/tests/fixtures/hidden` has both cases: `stash_both` (two names, accepted only if
they are two files: [Two spellings, one file](../safety/check.md#two-spellings-one-file); with
the facts, the macro compares them at run time and orders the two jobs if they are one file) and
`stash_same` (one file twice, a conflict that `cargo psync fix` resolves with `#[psync::seq]`).

The checker knows where each chain may first exit and where it ends, so a chain that ends in
`r1?` after another chain's write is not a speculative write: sequential code ran that write
before the exit too (`stash_tail` in the fixture).

## Not yet

- **Loops.** `for` and `while` in synchronous code are left as written. No prefetching or fission
  yet.
- **Compiler facts.** `cargo psync build` records what each callee does, but the macro does not
  yet use those facts to decide which statements block, so helpers need `#[psync::par]`.
- **The *thread* effect in the certificates.** A region the effect changes is not certified
  ([certificates](../safety/certificates.md)); the Lean model has no threads to place calls on.

The step from whole statements to threads is proved: `micro_level_correct` in
[`MicroSteps.lean`](../safety/proved.md#statements-on-threads-microstepslean) shows that any
interleaving of a level's micro-steps ends as the level run statement by statement, given
footprints that cover every micro-step. The [soundness argument](./design.md#soundness-argument)
explains why data-race freedom lets threads be modelled that way.

## Exercises

1. In `three_downloads`, make `b` use `a` too. What does the explanation print, and how long does
   the function take now?
2. Remove `#[psync::speculate]` from one of the two later `if`s in `prepare_tools_speculate`
   (`examples/phase2.rs`). Which edge comes back, and what does the measurement become?
3. Why is a `let guard = m.lock().unwrap();` a barrier, while
   `*m.lock().unwrap() += 1;` may move? (Hint: when is the guard dropped?)

<details>
<summary>Answers</summary>

1. `b` now reads `a`, so both later statements wait for it:

   ```text
     region 0:
       n0: a = slow (log , "a" , 100 ,… [blocks] {write unknown (slow)}
       n1: b = slow (log , "b" , 100 ,… [blocks] {write unknown (slow)}
       n2: c = slow (log , "c" , 100 ,… [blocks] {write unknown (slow)}
       n0 -> n1 (reads `a`)
       n0 -> n2 (reads `a`)
       level 0: n0
       level 1: n1 || n2
     unclassified (ordered writes to anything): slow
   ```

   Still two steps: `a` alone, then `b` and `c` together, so about 200 ms, as before. Only the
   shape of the schedule changed.
2. It depends on which one. Without `#[psync::speculate]` on the second `if`, the edge
   `n0 -> n1 (may exit before fs::write runs)` comes back: the first `if` may return an error,
   and the second writes a file. The schedule becomes `level 0: n0->n1 || n2`. Without it on the
   third, two edges come back, `n0 -> n2` and `n1 -> n2`, because either earlier `if` may return
   before the third writes: `level 0: n0 || n1`, then `level 1: n2`. Either way two downloads run
   one after the other, so about 100 ms instead of 51 ms (about 1.5× instead of 3×). Measure it
   with `cargo run --release --example phase2 --no-default-features --features std`.
3. The guard lives as long as its binding. `let guard = ..` keeps the lock until the end of the
   block, so everything after it runs inside the critical section, and moving the statement would
   move the section's start. In `*m.lock().unwrap() += 1;` the guard is a temporary, dropped at the
   end of that statement: the lock covers exactly the statement, wherever it runs, and the lock
   itself keeps the two updates from overlapping.

</details>

## What you can now decide yourself

- Whether a synchronous function can gain anything: only from statements that block, found by
  path or marked `#[psync::par]`.
- Whether two blocking statements may run on two threads: by the same rules as in async code,
  plus `Send` for what the jobs share.
- What psync does with a panic in a job: catches it, and replays it where sequential code would
  have panicked.

## Where to start reading

- Matteo Frigo, Charles Leiserson and Keith Randall, *The implementation of the Cilk-5 multithreaded language*, PLDI 1998: fork-join parallelism in a C-like language.
- Robert Blumofe and Charles Leiserson, *Scheduling multithreaded computations by work stealing*, Journal of the ACM, 1999: the scheduler behind it.
- J. Gregory Steffan and Todd Mowry, *The potential for using thread-level data speculation to facilitate automatic parallelization*, HPCA 1998: parallelising sequential code that was not written for it.

Forward from Cilk-5, papers that mention *Rust* or *Rayon*. [The literature, mapped](../literature.md#speculation-and-external-synchrony) places this line among the others.
