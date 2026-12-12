# Attributes and hints

## Definitions

- An **option** configures `#[psync::graph(..)]` for the whole function it is on.
- A **hint** is an attribute on one statement or loop inside such a function. It tells psync
  something the tokens cannot show, and is removed before the compiler sees the code.
- A **declaration** (`calls = ..`, `effects(..)`, a spec) says what calls do. psync trusts it,
  and [`cargo psync check`](../safety/check.md) checks it against the callees' bodies.

## `#[psync::graph(...)]`

Goes on an `async fn`, including methods and `async fn main` (put it above `#[tokio::main]`, `#[tracing::instrument]` and other attributes; inside an `#[async_trait]` impl, on the method: [Other attribute macros](../guide/patterns.md#other-attribute-macros-async_trait-instrument-tokiomain)). It
also rewrites async blocks and async closures inside the function it is on. On an ordinary `fn`
it runs statements marked `#[psync::par]` on threads ([Synchronous code](../phase2/using.md),
with the `std` feature). A bare `#[graph]`
works when `psync::graph` is imported.

| Option | Default | Meaning |
|---|---|---|
| `bound = N` | `16` | at most `N` loop iterations' prefixes in flight, per loop; must be at least 1 |
| `explain` | off | print the dependency graph, loops and barriers to stderr at compile time |
| `off` | off | compile the function as written; hint attributes are removed |
| `profile` | off | compile the function as written, and report each statement that awaits, with its line and time, to the clock and sink given to `psync::profile::install` ([Getting a trace](../guide/predicting.md#getting-a-trace)) |
| `crate = path` | `::psync` | path to the psync crate in generated code, for re-exports |
| `strict` | off | unclassified calls are writes to anything, even under `guess`. Since 2026-11-28 that is the default for a call without a known verb, so `strict` changes something only together with `guess` |
| `guess` / `guess = none \| verbs \| all` | `verbs` | how far names are facts: `verbs` (the default), a known verb decides and a call without one is an ordered write to anything; `none`, names decide nothing; `all` (bare `guess`), a call without a verb reads, as psync did before 2026-11-28, with a warning at every build ([Unclassified calls](../safety/effects.md#unclassified-calls)) |
| `calls = read` / `write` / `write_independent` / `independent` | none | a mark for the whole function: unclassified calls read (even with `strict`) or write; the `independent` forms also make every statement `#[psync::independent]` ([Marking a whole function](../safety/effects.md#marking-a-whole-function)) |
| `speculate` | off | writes may run before earlier exits everywhere in the function |
| `path_text` | off | compare files by path text, as before 2026-11-26, instead of by identity (device and inode, resolved symlinks); literal paths that differ are then never gated ([Owned files](../internals/schedule.md#owned-files-files-not-spellings)). `owned_files` names the default explicitly |
| `yield_every = N` | off | insert `psync::yield_now().await` at the start of every loop body in async code, every `N` iterations ([Yield injection](../guide/executor.md#yield-injection)) |
| `effects(read(a, ..), write(b, ..), ordered(c, ..))` | none | extra verbs (whole names or first `_`-separated words) for the [effect analysis](../safety/effects.md). For one method of one API, prefer a [resource spec](../guide/specs.md) |
| `observe(x, ..)` | none | the hidden state behind the binding `x`, or in a static named `x`, is measured on purpose (a test's counter, a log): it orders nothing, and certificates list it. On a `static`, `#[psync::observed]` does the same |
| `consistency = strict \| assumed` | `assumed` | `strict`: calls on one service keep their order, even those declared independent, since another client may see it ([The shared world](../safety/shared-world.md)) |
| `snapshot(kv)` | none | run the function's calls on the store `kv` (a `psync::snapshot::Kv`) as a snapshot region: overlap them, then check at one moment that no other client came between, and replay if one did ([Checking it: snapshot regions](../safety/shared-world.md#checking-it-snapshot-regions)) |
| `baseline = resync` | none | for comparisons only: schedule by ReSynchronizer's rules (within one block, one effect per environment, no gates, no hints); see [Measured: the same functions under ReSynchronizer's rules](../novelty.md#measured-the-same-functions-under-resynchronizers-rules) |

Options are comma-separated: `#[psync::graph(bound = 4, explain)]`. Anything else is a compile
error that lists every option. The list comes from the same table the parser matches
(`OPTIONS` in `psync-graph/src/options.rs`), so it is always this one.

A crate's `psync.toml` holds its [resource specs](../guide/specs.md), and two settings that
`cargo psync check` reads: `consistency = "strict"` makes the check fail wherever an overlap
relies on other clients (the schedule changes only with the function's option above), and
`files = "distinct"` states that differently spelled paths are different files, a premise the
check and the certificates then accept with a note
([Two spellings, one file](../safety/check.md#two-spellings-one-file)).

## Hints

| Hint | On | Effect inside `#[psync::graph]` |
|---|---|---|
| `#[psync::seq]` | any statement | the statement is a barrier: it and everything around it keep their order; on a `for` loop, the loop is not prefetched |
| `#[psync::fresh]` | `let x = init;` with one binding | the `let` stays in place, and each concurrent chain that uses `x` begins with its own `let x = init;`; uses of `x` are not conflicts |
| `#[psync::independent]` | `for` or `while` loop | skip loop-carried-state and cross-iteration effect checks for prefetch and fission; required for `while` loops |
| `#[psync::independent]` | any other statement | its effects commute with those of the statements around it; data dependencies still apply |
| `#[psync::par]` | a statement of a synchronous (`fn`) function, a statement after the last await of a chain in async code, or a `#[psync::stream]` loop | worth a thread: it may run on another thread beside independent statements; in async code, beside the CPU tails of other chains ([CPU work after the I/O](../phase2/using.md#in-async-code-cpu-work-after-the-io)); on a streamed loop, the rests ready together run on threads ([Rests on threads](../guide/loops.md#rests-on-threads-psyncpar-on-a-streamed-loop)) |
| `#[psync::speculate]` | statement or `for` loop | its writes may run before earlier exits, or for later items before an earlier item ends the loop |
| `#[psync::stream]` | prefetched `for` loop in async code | each item's rest runs as soon as its prefix has finished, while later prefixes are pending ([Streamed rests](../guide/loops.md#streamed-rests-psyncstream)) |
| `#[psync::observed]` | a `static` | the state is measured on purpose, as `observe(..)` says for a binding |
| `#[psync::spec(access)]`, `#[psync::spec(method = access)]` | a statement | a [resource spec](../guide/specs.md) at its first use: the method's calls read, write or are ordered as declared, here and in later calls of the same method in the function |

Outside a `#[psync::graph]` function, a hint on a statement or expression does not compile
(`error[E0658]: custom attributes cannot be applied to statements`): stable Rust runs no
attribute macro there, and only `#[psync::graph]` removes hints before the compiler sees them.

## Names psync treats specially

Every list of names psync reads (verbs, pure and ordered methods, guards, delays, clock calls,
blocking calls, SQL words, logging and pure macros) is on [Names psync knows](names.md), included
from the source.

## What you can now decide yourself

- Which option or hint expresses what you know about a function, and which only tells psync to
  trust you.
- Where a setting belongs: on one statement (a hint), one function (an option), or the whole
  crate (`psync.toml`).
- What psync does without any of them: verbs decide, calls without a verb are ordered writes,
  and files are compared by identity.

## Where to start reading

- Leonardo Dagum and Ramesh Menon, *OpenMP: an industry-standard API for shared-memory programming*, IEEE Computational Science and Engineering, 1998: the shape of attribute-driven parallelism.
- Robert Bocchino et al., *A type and effect system for deterministic parallel Java*, OOPSLA 2009: checked annotations.

This is a reference page; the papers behind each attribute are in the chapter that introduces it.
