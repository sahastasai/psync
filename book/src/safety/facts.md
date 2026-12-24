# Scheduling with compiler facts: `cargo psync build`

[`cargo psync check`](./check.md) tells you where the macro's guesses were wrong.
`cargo psync build` stops it from guessing. The compiler's knowledge of every callee goes back
into the macro, which schedules with it:

```sh
cargo psync build            # facts, check the facts-driven schedule, then cargo build
cargo psync check --facts    # the same, without the final build
cargo psync fix              # insert #[psync::seq] wherever a plain build would be wrong
```

This closes the loop that step 3 of Phase I ([Where psync is going](../introduction.md#where-psync-is-going)) describes. The compiler (HIR and MIR, with
types and calls resolved) refines the graph the macro builds from tokens, and separately validates
the schedule that comes out.

## Definitions

- A **fact** is what the compiler found one call site does: its effects and targets, whether it
  may panic, and whether some callee was opaque.
- A call is **opaque** when some callee could not be seen through: a function pointer, a `dyn`
  method without an implementation in the build, foreign code.
- **Class-hierarchy analysis** resolves a `dyn` call to every implementation of the trait in the
  build, and takes the union of their effects.

## The loop

```text
 1. cargo check + psync-driver        every crate: effect summaries, trait impls, and a fact for
                                      each call site in #[psync::graph] functions
 2. link                              resolve dyn/generic trait calls over the whole build
                                      -> target/psync/facts.tsv
 3. cargo check + driver, PSYNC_FACTS the macro schedules with the facts; the driver checks
                                      the result
 4. cargo build, PSYNC_FACTS          the real build, same schedule
```

A fact belongs to a source location: the file, line and column where the callee's name is written.
The macro computes the same key from its tokens' spans (`proc_macro::Span::line` and `column`). A
fact is used only if the callee's name at that location still matches, so facts from before an edit
are ignored rather than misapplied. The generated code reads `option_env!("PSYNC_FACTS_STAMP")`,
which makes cargo rebuild an annotated crate whenever the facts change.

## Following one fact back to source

A fact is useful only when the macro can connect it to the call it describes. The driver records a
source key made from the canonical file path and the start of the callee name: line and column, with
columns starting at 1. For example, in `store.checkpoint()`, the key points to `checkpoint`, not to
the whole statement. The fact also stores that spelling. When the macro looks it up, both the source
key and callee name must match; moving or renaming the call makes the old entry unusable.

That rule is a freshness check, not a proof that the source file has not changed in every possible
way. The build pipeline regenerates facts before using them, and the name check prevents a fact at a
reused location from being applied to a different callee. A small edit can shift later columns or
lines, so regenerate facts with `cargo psync build` rather than trying to preserve `facts.tsv` by
hand.

For example, suppose a build records that `catalog.create_view(..)` only reads. If the call still
matches its source key and spelling, the macro can use that read effect instead of treating the name
as a write. If the call is renamed to `catalog.replace_view(..)`, the old fact does not match; the
macro falls back to its name-based classification until the next facts pass. This is why the file is
build output, not a hand-maintained annotation.

## What the facts change

For each call with a fact, the macro uses the compiler's effects instead of the name's.

- **Fewer false refusals.** `catalog.create_view("a.sql")` sounds like a write. If its body only
  reads, two calls overlap.
- **Effects hidden in callees.** A helper named `warm()` that writes `cache.json` is a write to
  that file, so it stays ordered with a read of it.
- **Panics are exits.** A callee that panics on purpose (`unwrap`, `expect`, `panic!`, `assert!`,
  `unreachable!`, directly or through the user's own functions) counts as an exit. A write after it
  waits for it, and a loop whose body may panic counts as one that can end early. Panics inside
  libraries are not counted; nearly every library function could panic somewhere.
- **Opaque calls stay conservative.** When some callee could not be seen through, the fact is
  marked opaque. Examples are a `dyn` trait of another crate (`AsyncWrite::poll_shutdown`), a
  function pointer, or a trait with no implementation in the build. The macro then applies the
  compiler's effects *and* the name's guess.
- **Macros the tokens cannot see into.** Without facts, a macro psync does not know is an
  ordered write of anything (`internal_err!: its arguments are not seen`). The driver writes a
  fact for each invocation, keyed at the macro's name (`internal_err!`): the effects of every call
  its expansion makes, the `static mut`s it names as writes, and whether it may panic (`panic!`,
  `unwrap`), which makes it an exit. The macro uses that fact only when the macro is given literals alone. Two
  rules make that safe. First, only a `macro_rules!` macro defined outside the function gets a
  fact. Hygiene keeps its expansion from naming the function's locals, except through its tokens,
  and literals pass none; names a format string captures (`"bad {a}"`) still count as reads.
  Second, the fact is opaque, and the macro stays an unknown write, when the expansion may leave
  the function or a loop (`return`, `?`, `break`), wait (`.await`), write through a pointer, call
  through a function pointer, run inline assembly, or include another file's code. Proc macros,
  std's and the compiler's built-in macros, and macros defined inside the function get no fact.
- **What runs after a send or spawn stays after.** A task's code and a channel's receiver run
  after the call that starts or feeds them. A database read followed by a send must not overlap
  it: the receiver could write the database before the read completes. A spawn of a closure or
  async block in your code adds that body's effects and nothing more. Any other spawn, and every
  send, runs code psync does not see, which may do anything: reach any external service (a
  database, a server), write any file, or change any of the program's own state (a static, a
  shared cell). It keeps its place against all of them. A receiver loop in your code is not
  followed either, since it may hand the message on through shared memory.

The test fixture shows all of it. Without facts, `cargo psync check` reports 29 warnings in 24
functions. With facts, the macro produces a schedule with none. Nineteen functions are kept in
order: `start`, `login`, `snapshot`, `tour` (its `visit` writes a file through a mutual
recursion), `release` (its `fs::copy` writes its second path), `boot` (its `parse_config` may
panic before a write), the `sync_dirs` loop, `stash_same` and `keep_same` (one file twice),
`shared`, `counted`, `journaled`, `nested` and `appended` (hidden state that two chains share),
`posted`, `chosen` and `queued` (an HTTP request set through `.method(..)` with a POST or with
a method from a variable, and a request handed to another task over a channel: each an ordered
write), and `thread_cache` and `thread_cache_first` (a call that reads a `thread_local!` stays
on the calling thread). Six gain concurrency: `views` (its `create_view` only reads), `stash_both` and `keep_both`
(their helpers write the paths they are given, now compared at run time), `hit_and_miss` and
`probed` (two statics, or observed state), and `two_gets` (two literal `Request::get`s, reads
under RFC 9110). In `stash_same_tails`, the CPU tails of two async chains write one file: with
facts the second write waits for the first, while the two chains' awaits still overlap.
`psync-check/tests/fixture.rs` reads this paragraph: the counts, and the
functions named outside parentheses, must be what the fixture gives.

## On real code

| Function | Names only | Compiler facts |
|---|---|---|
| DataFusion `ListingSchemaProvider::refresh` | loop not prefetched (`create` reads as a write) | **loop prefetched**: the `dyn TableProviderFactory::create` resolves to implementations that only read |
| DataFusion writer `shutdown` loop | sequential | sequential: `AsyncWrite::shutdown` on a real writer writes |
| kube-rs `dynamic_api` `main` | client setup overlaps `tracing` init | in order: client setup may run a credential process, and `tracing` init may print |
| the other 8 annotated functions | | unchanged |

Both benchmark branches report 0 warnings with and without facts. A from-scratch check takes 74 s
(kube-rs) and 95 s (DataFusion) on 16 cores. An incremental `check --facts` recompiles only the
annotated crates: 3.4 s on kube-rs and 26 s on DataFusion.

Two lessons from getting there:

- An early version marked `writer.shutdown()` as having no effects. It resolves to tokio's generic
  `AsyncWriteExt::shutdown`, which writes through a `dyn AsyncWrite` the driver never sees. The
  driver now classifies the I/O traits themselves (`AsyncWrite`, `io::Write`, `AsyncRead`,
  `io::Read`) on real readers and writers. It marks any call through another crate's trait object
  as opaque.
- A crate built twice with different features contributes two facts for one site. They are merged
  conservatively: every effect from either, and panicking or opaque if either says so.

## `dyn` calls: link-time class-hierarchy analysis

The compiler can only resolve a trait-object call to its implementations when it sees all of them.
When a crate is compiled, it sees only its dependencies. DataFusion's
`ListingSchemaProvider::refresh` calls `self.factory.create(..)` on an
`Arc<dyn TableProviderFactory>`. Its main implementation, `ListingTableFactory`, is in the
`datafusion` crate, which depends on the crate that makes the call. No single compilation can
see the implementation from the call.

So the driver defers those calls:

1. A call to a trait method through `dyn`, or on a generic the compiler cannot resolve, is
   recorded as *deferred*, keyed by the trait method's stable definition hash. A library's trait
   called in the user's code is deferred too; its implementations inside libraries rest on library
   opacity, which the certificate prints as a premise.
2. Every crate also records which of its methods implement which trait methods. A trait's default
   body (a provided method) counts as an implementation of itself: it is what runs for every type
   that does not override it, and such a type has no method of its own to record.
3. After the build, the link step takes the union over every implementation in the build,
   transitively: an implementation may defer further calls. This is class-hierarchy analysis over a
   closed world, the build itself.

The result goes back to the driver too (`PSYNC_LINKED`). A second check pass then reports conflicts
that only `dyn` resolution reveals. In the fixture, `store.checkpoint()` on a `&dyn Store` writes
the file the next call reads.

The closed-world assumption is the limit. A crate outside the build can implement your trait and
be passed in at run time, for example a plugin. Facts are valid for the build they were computed
in. Trait methods with no implementation in the build are treated as opaque.

## `cargo psync fix`

`cargo psync fix` runs the check and inserts `#[psync::seq]` before every statement with a
warning, or before the loop for a loop warning, with the statement's indentation:

```rust,ignore
    #[psync::seq]
    for d in dirs {
        helpers::stamp(&d).await?;
    }
```

On a copy of the fixture it inserts 7 hints, after which `cargo psync check` reports 0 warnings.
`#[psync::seq]` is the safe fix, not always the best one. For idempotent writes,
`#[psync::speculate]` keeps the concurrency. With `cargo psync build`, no hint is needed at all.

## Exercises

The answers to 1 and 2 come from `cargo psync build` on a one-file crate.

1. ```rust,ignore
   impl Db {
       pub async fn create_view(&self, name: &str) -> io::Result<String> {
           std::fs::read_to_string(format!("{name}.sql"))
       }
       pub async fn get_totals(&self, name: &str) -> io::Result<String> {
           std::fs::read_to_string(format!("{name}.csv"))
       }
   }

   #[graph(explain)]
   pub async fn report(db: &Db) -> io::Result<(String, String)> {
       let view = db.create_view("sales").await?;
       let totals = db.get_totals("sales").await?;
       Ok((view, totals))
   }
   ```

   What does a plain build schedule, and what does `cargo psync build` schedule?
2. Now `create_view` writes `format!("{name}.sql")` instead of reading it. `get_totals` still
   reads `{name}.csv`, a different file. What does `cargo psync build` do, and why?
3. You run `cargo psync build`, then add a line at the top of the file and run a plain
   `cargo build` with the same `PSYNC_FACTS`. Can the old facts be applied to the wrong calls?
4. Your crate defines `trait Store`, and a plugin loaded at run time implements it. What do the
   facts say about `store.checkpoint()` calls, and can they be wrong?

<details>
<summary>Answers</summary>

1. A plain build keeps them in order: `create` is a write verb, so
   ``n0 -> n1 (write `db` "sales" (create_view) vs read `db` "sales" (get_totals))``. With facts,
   both are reads, ``{read file (create_view, per the compiler)}``, and the level is `n0 || n1`.
2. It keeps them in order:
   ``n0 -> n1 (write file (create_view, per the compiler) vs read file (get_totals, per the compiler))``.
   The driver keeps a file target only when it is a string literal. A path computed inside the
   callee is "some file", and a write to some file may be the file the other call reads.
3. No. A fact is keyed by the file, line and column of the callee's name, and is used only if the
   name written there still matches. The shifted calls find no fact (or one for another name)
   and fall back to their names. That is a plain build's schedule, which may be less concurrent,
   or miss what only the facts showed. The stamp makes cargo rebuild when the facts change, but
   not when the source does, so run `cargo psync build` again after editing.
4. The facts take the union of every implementation in the build. The plugin is not in the
   build, so its effects are missing: the closed-world assumption fails. Declare what plugins may
   do (`effects(write(checkpoint))`), or keep such calls `#[psync::seq]`.

</details>

## What you can now decide yourself

- What the macro would do differently with the compiler's help: run what only sounded like a
  write, keep in order what only sounded like a read.
- Whether a fact still applies after an edit: only where the call's name at that position still
  matches.
- When to use `cargo psync build` over `cargo build`: whenever helpers' names do not say what
  their bodies do.

## Where to start reading

- Thomas Reps, Susan Horwitz and Mooly Sagiv, *Precise interprocedural dataflow analysis via graph reachability*, POPL 1995: facts as summaries.
- Jeffrey Dean, David Grove and Craig Chambers, *Optimization of object-oriented programs using static class hierarchy analysis*, ECOOP 1995: facts about dynamic calls.
- George Necula, *Proof-carrying code*, POPL 1997: facts shipped with code, and checked.

Forward from Necula (1997), papers that mention *certifying compilers*. [The literature, mapped](../literature.md#translation-validation) places this line among the others.
