# The pipeline

The rest of the book is about what psync does. This part is about how.

## Definitions

- A **pipeline** is a sequence of stages, each taking the previous one's output. psync's runs
  inside the compiler, once per annotated function.
- A **node** is a statement psync may move; a **barrier** is one it may not, and nothing moves
  across it. A **region** is a run of nodes between two barriers.
- A **chain** is a sequence of nodes that runs in order. A **level** is a set of chains that run
  at the same time; levels run one after another.
- A **gate** orders two chains of one level at run time, when their targets (files, URLs, keys)
  turn out to overlap.
- A **fact** is what the compiler found a call really does, read by the macro in place of the
  call's name (`cargo psync build`).

## The crates

The code lives in four crates:

| Crate | Role |
|---|---|
| `psync-macros` | the proc-macro entry points (`graph`, `seq`, `fresh`, `independent`, `speculate`, `par`, `spec`, `observed`); `graph` calls `psync_graph::expand` |
| `psync-graph` | the analysis and code generation, an ordinary library (also used by `psync-expand`, `psync-scan`, `psync-predict` and `psync-cert`) |
| `psync` (`src/graph_rt.rs`, exported as `psync::__private`) | the small runtime the generated code calls |
| `psync-check` | `cargo psync` and `psync-driver`, a compiler driver that reads MIR: it checks what the macro generated, and writes the facts ([From MIR to summaries](./compiler.md)) |

The proc macro is a thin wrapper, so the whole analysis can be tested and run outside the compiler.
`psync-expand` does exactly that.

## From attribute to code

`psync_graph::expand(attr, item)`:

1. Parses the options (`bound`, `explain`, `off`, `strict`, `calls`, `guess`, `speculate`,
   `effects(..)`, `observe(..)`, `consistency`, `snapshot(..)`, `path_text`, `profile`,
   `yield_every`, `crate`; see [Attribute options](../reference/attributes.md)), and reads the
   crate's `psync.toml` and `#[psync::spec]` hints. If `off` is set, or `PSYNC_GRAPH=off`, it only
   strips hint attributes and returns the function; `profile` instead times every awaiting
   statement, for `psync-predict`.
2. Builds a **`Scope`** of mutability facts for the whole function. These are the `mut` bindings,
   the bindings that hold `&mut` values (including `&mut self` and `&mut T` parameters), and the
   `#[psync::fresh]` bindings with their initializers.
3. Runs the **`Rewriter`** (`rewrite.rs`) over the body. It is a `syn::visit_mut::VisitMut` that
   handles blocks innermost first. It rewrites the body of an `async fn`, async blocks and async
   closures, and the body of a synchronous function (Phase II: blocking calls marked
   `#[psync::par]` run as jobs on threads, see [Synchronous code](../phase2/using.md)). It skips
   nested items. Loops are rewritten only in async code.
4. With `yield_every = N`, inserts a yield to the executor at the start of every Nth iteration of each
   loop (`YieldInjector`), so a long loop cannot hold back other tasks.
5. Inserts `const __PSYNC_GRAPH: Option<&str> = option_env!("PSYNC_FACTS_STAMP");` at the top of
   the body. It marks the function for `cargo psync`'s driver, and makes cargo rebuild the
   function when its compiler facts change. It has no effect at run time.
6. Strips the hints, and prints the report if `explain` was given.

For each block, the rewriter does five steps:

```text
 statements
    │  for/while loops ──► loops/: prefetch, guards, fission, flattening
    ▼
 hoist_tail          an awaited block value becomes `let t = ..; t`
    ▼
 expose_awaits       awaits in scrutinees, arguments, receivers and if-branches become bindings
    ▼
 schedule_block      classify each statement; split into regions at barriers
    ▼
 schedule_region     graph → chains → levels → generated joins
```

A block whose regions all stay sequential is emitted **exactly as written**. Hoisting is undone
too. So psync never changes a block it cannot speed up. (The function as a whole still gains the
`__PSYNC_GRAPH` constant of step 5.)

## The modules

| Module | What it decides |
|---|---|
| `classify.rs` | node or barrier; awaits, exits, effects; labels |
| `access.rs` | which variables and field paths a statement reads and writes |
| `effects/` (`names.rs`: the name lists; `finder.rs`: a statement's calls and targets) | what a call does outside the program: files, network, services, processes, hidden state |
| `specs.rs` | resource specifications (`psync.toml`, `#[psync::spec]`): declared instead of guessed |
| `facts.rs` | the compiler's facts, when `cargo psync build` supplies them |
| `hoist.rs` | how to split a statement so its await becomes its own node |
| `schedule.rs` | edges, chain fusion, levels, and the generated join |
| `gates.rs` | targets compared at run time: the relaxed plan and its gates |
| `exits.rs` | how `?`/`return`/`break`/`continue` are recorded and replayed |
| `loops/` (`shape.rs`: a body's scope and exits; `items.rs`: per-item code and target checks) | loop prefetch, guard hoisting and inversion, fission, nested-loop flattening |
| `rewrite.rs` | the walk that ties it together |

The next chapters take them one at a time. The rest of `psync-graph/src` serves them:

| File | What it holds |
|---|---|
| `lib.rs` | `expand`, the macro's entry, and `transform_fn`, which runs the steps above |
| `options.rs` | the `#[psync::graph(..)]` options: what each means, and parsing them |
| `report.rs` | what the analysis found (`Report`), and `explain`, which prints it |
| `cert/` (`loops.rs`: prefetched loops) | certificates of the schedules, for `psync-cert` and `cargo psync cert` |
| `predict.rs` | what psync's schedule would make of a measured run (`psync-predict`) |
| `touches.rs` | effects verified at run time: what a statement really did, against its effect list |
| `profile.rs` | `#[psync::graph(profile)]`: the function as written, every awaiting statement timed |
| `cli.rs`, `bin/` | the command-line tools: `psync-expand`, `psync-scan`, `psync-predict`, `psync-cert` |
| `tests.rs` | the unit tests of reports and edges ([Adding a test](../contributing/tests.md)) |

## Exercises

For each question, name the module (or step) where you would look first.

1. The report shows ``n1 -> n3 (writes `cache`)`` for `cache.peek(k)` on `let mut cache`, and you
   know `peek` only reads.
2. `let n = api.count().await.len();` is one node, but you expected the `len()` to be split off.
3. A loop's prefix was not prefetched, and the report names a write that every iteration performs.
4. An error came back from the wrong statement when two statements failed together.
5. You want to see what psync does with a function without building your crate.

<details>
<summary>Answers</summary>

1. `access.rs`, which decides that a method on a `mut` binding writes unless it looks read-only.
   `peek` is neither in the pure list nor has a read-only prefix (`get`, `is_`, `len`, ...), so
   it counts as a write. Called through `let c = &cache;` it does not: a shared reference is not
   a `mut` binding. (`c.peek(2)` is still an ordinary statement, so it keeps its order with other
   ordinary statements.)
2. `hoist.rs`. A binding whose value is itself awaited is already its own node, so there is
   nothing to split: `len()` runs right after the await in the same chain, and costs nothing.
3. `loops/`, which takes the prefix and checks what the rest of the body writes.
4. `exits.rs`, which records exits and replays them in source order. A wrong order there would
   break the guarantee that `replay_correct` in `verify/Schedule.lean` proves for the model.
5. `psync-expand FILE LINE`, which runs `psync_graph::expand` outside the compiler. The proc macro
   is a thin wrapper around the same function.

</details>

## What you can now decide yourself

- Which stage to read first for a question about a schedule: the table above maps each kind of
  surprise to one module.
- Whether a function was rewritten at all: a block with no level of two chains comes out as
  written.
- Whether a result came from tokens alone or from the compiler's facts: `cargo build` uses tokens,
  `cargo psync build` facts.

## Where to start reading

- Ellen Arteca, Frank Tip and Max Schäfer, *Enabling additional parallelism in asynchronous JavaScript applications*, ECOOP 2021: another whole pipeline for the same goal.
- Simon Marlow, Simon Peyton Jones, Edward Kmett and Andrey Mokhov, *Desugaring Haskell's do-notation into applicative operations*, Haskell Symposium 2016: the same goal inside a compiler.
- Alfred Aho, Monica Lam, Ravi Sethi and Jeffrey Ullman, *Compilers: principles, techniques, and tools*, 2nd edition, 2006: the stages, in general.

Compare each stage of psync's pipeline with ReSynchronizer's; their section on soundness is the contrast. [The literature, mapped](../literature.md#rewriting-client-code-for-io) places this line among the others.
