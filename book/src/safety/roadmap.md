# Roadmap: beyond tokens

The [effect analysis](./effects.md) closed the largest gap: psync no longer runs recognized writes
before an earlier exit, and it keeps operations on one file or service in order. But it still
reads names, not meaning. This chapter collects what would make the guarantees stronger, roughly
in the order it would pay off. Each item says what problem it solves, the idea, and what it costs.

The goal stays the one in the proposal: *the generated program is logically identical to the
sequential one*. In practice that means two properties:

1. **Same exits.** The function returns the same value or error from the same place. psync
   guarantees this today by replaying exits in program order.
2. **Same effects.** The outside world sees the same operations, each resource in the same order,
   and nothing the sequential program would not have done. psync guarantees this today only for
   effects it recognizes, and only as far as targets can be told apart from tokens.

Everything below strengthens the second property.

## Definitions

- An analysis is **sound** when everything it allows is safe: it may refuse a safe schedule, never
  accept an unsafe one. It is **precise** when it refuses few safe ones.
- A **runtime check** decides at run time what the analysis could not decide while compiling,
  and falls back to the order as written.
- An item's **status** says what of it is built and what is next.

## 1. Runtime disambiguation of targets

**Problem.** `fs::write(&a, ..)` and `fs::read(&b)` conflict today, because `a` and `b` may name the
same file. In a loop, psync *assumes* that items name different objects, which is false for a list
with duplicates.

**Idea.** Do what vectorizing compilers do with runtime alias checks. When both targets are pure
expressions, evaluate them first and branch:

```rust,ignore
if __psync_target(&a) != __psync_target(&b) {
    /* concurrent schedule */
} else {
    /* sequential schedule */
}
```

For loops, collect the targets of the prefetched writes into a set before starting. Fall back to
sequential order from the first duplicate. File paths can be compared after lexical normalization,
and optionally after `canonicalize` (one extra syscall per path).

**Result.** The loop assumption becomes a check, and computed targets stop blocking concurrency.
**Cost.** Code size, one comparison per pair, and the rule that target expressions must be pure.

**Status.** Built for loops ([Checking per-item files](../internals/loops.md#checking-per-item-files)):
files, HTTP URLs and Redis keys. When every per-item target can be evaluated ahead, the items'
targets are compared before the loop starts, and with a duplicate the loop runs as written; when
one cannot, distinct items are still assumed. Straight-line asynchronous code is built
too ([Paths compared at run time](../internals/schedule.md#paths-compared-at-run-time)). It does
not branch between two schedules. Each dropped dependency becomes a gate that orders the two
chains when their paths overlap. Since then the rest of it is built too: files are compared by
identity, not text, by default ([Owned files](../internals/schedule.md#owned-files-files-not-spellings));
URLs and Redis keys have gates of their own; synchronous code blocks on a gate that opens on drop;
and `cargo psync check` knows a gate from its `gated_by::<ON, PAIRS>()` marker. A gate is built
only from at least one pair to compare. What is left: targets the macro cannot see (a path a
callee names itself), which stay ordered.

## 2. Effect contracts checked by the type system

**Problem.** Names lie. `cache.get(k)` may write a refresh, and `factory.create(..)` may only build a
value in memory. A proc macro cannot look up what a callee does.

**Idea.** Let crates declare effects on *types*, and let rustc check psync's guess. Most client APIs
already give each operation its own type: AWS fluent builders (`GetObjectFluentBuilder`), kube's
`Api<K>` methods, reqwest's `RequestBuilder`. psync would ship a trait:

```rust,ignore
pub trait Effect { const KIND: EffectKind; }       // Read, Write, Ordered
impl Effect for aws_sdk_s3::operation::get_object::builders::GetObjectFluentBuilder {
    const KIND: EffectKind = EffectKind::Read;
}
```

Those impls would live in small `psync-effects-*` crates per ecosystem, which the orphan rule
allows because psync owns the trait. At every call it classified, the generated code would emit a
zero-cost assertion, `psync::__private::claims::<Read, _>(&builder)`. When the type has an impl
that disagrees with the name, compilation fails with a message pointing at the call. For your own
functions, `#[psync::effect(read)]` on the definition would generate the impl for a marker type
that the function returns.

**Result.** Name-based classification becomes a *checked* claim wherever an ecosystem crate covers
the API, which is most of the I/O in the audit.
**Cost.** Maintaining impls for popular crates, and `const` evaluation in generated code.

## 3. An effect sanitizer for tests

**Problem.** Static analysis will always miss something: a callee that writes, two clients to one
server, a symlink. ReSynchronizer and similar tools rely on the project's tests passing, which
says little about effects that tests do not assert on.

**Idea.** A dynamic checker in the spirit of ThreadSanitizer, but for the outside world:

1. With `PSYNC_AUDIT=1`, generated code wraps each chain's `poll_step` in
   `__private::enter(chain_id)`/`leave()`, which sets a thread-local *current chain* and records
   when each chain started and finished, and whether its result was used or discarded by an
   earlier exit.
2. An effect log captures what actually happened, attributed to the current chain:
   - **files and processes**: an `LD_PRELOAD` shim, or `seccomp` user notification on Linux, records
     `openat` with write flags, `unlink`, `rename`, `mkdir`, `execve`;
   - **network**: a `tracing` layer, or a `tower`/`reqwest` middleware that records method and URL,
     and a hyper header (`x-psync-chain`) for server-side logs;
   - **services**: kube's and the AWS SDK's existing interceptors.
3. After the test, the checker reports
   - **speculative writes**: a write in a chain whose output an earlier exit discarded;
   - **effect races**: two chains in flight at once, touching one path, URL or object, at least one
     writing;
   - **unexplained effects**: effects of calls the static analysis classified as reads or left
     unclassified, with the call site, ready to paste into `effects(..)`.

A cheaper variant is **differential tracing**: run the test suite with `PSYNC_GRAPH=off` and with
psync, record effect traces, and require that each resource sees the same sequence of operations.
The end-to-end benchmarks already did this informally ("both builds sent the same API requests").

**Result.** Every gap in the static model becomes a test failure with a precise report, instead of
a silent behaviour change.
**Cost.** A Linux-only shim for full coverage. Middleware alone is portable.

## 4. HTTP semantics

> **Built, in part.** A `Method::X` argument now decides read or write by RFC 9110, URLs compare
> as paths, and a `POST` conflicts with everything on its server
> ([Side effects](effects.md#domains-and-targets)). Idempotency is not used yet.

**Problem.** A service call is a read or a write, nothing finer. HTTP says more.

**Idea.** When a call names an HTTP method or uses a builder with a method argument
(`request(Method::PUT, url)`), use RFC 9110's classes:
- GET, HEAD and OPTIONS are *safe*: they behave as reads;
- PUT and DELETE are *idempotent*, which makes retries safe, though not running them when
  sequential code would not have;
- POST and PATCH are neither.

When the URL is a literal or a `format!` with a literal prefix, use its host and path as the target,
so writes to different hosts or collections do not conflict.

Idempotency is **not** the same as being safe to speculate. Deleting an object the sequential
program would have kept is still wrong. So idempotency only loosens *ordering* among repeated
identical writes, never the speculation rule.

## 5. Staging speculative writes

**Problem.** A write must wait for every earlier exit, even when its result is not needed until
much later.

**Idea.** For writes whose result only feeds `?`, use write buffering as in thread-level
speculation:
- **files**: write to a temporary file in the same directory when the chain runs, then `rename` it
  into place when the exits before it are replayed, or delete it if one of them leaves;
- **services with transactions or idempotency keys**: prepare the operation, then commit it at the
  replay point;
- **channels**: queue the message locally and send it at the replay point.

**Result.** The slow part (uploading the bytes) overlaps earlier work, and the visible part (the
rename or commit) still happens in program order, and only if sequential code would have done it.
**Cost.** Only some APIs offer a prepare/commit split, and it changes when errors surface:
a rename can fail after the upload succeeded.

## 6. Cancellation instead of completion

Today a join runs every chain to completion, and a loop runs every item's prefix, even after an
earlier exit. Dropping the futures of chains that an exit has made pointless would bound wasted
work. But cancelling a future in the middle of a write leaves partial state: a half-written file,
or a request the server got without the client reading the reply. So cancellation is only safe for
chains with no write effects, which the effect analysis can now tell. A follow-up: cancel
read-only chains early, and keep running chains that write.

## 7. Processes, the environment and the working directory

- **Arguments of `Command`.** `git config --get`, `ls` and `cat` read. Recognizing read-only
  subcommands of common tools would stop every process from conflicting with everything.
- **Working directory.** `env::set_current_dir` changes what every *relative* path means. Today it
  is an environment write. It should conflict with every file effect whose path is not absolute.
- **Environment variables** are process-global, shared with other threads that psync does not
  see. A write to them should be a barrier, not just an ordered effect.

## 8. Resolved types and calls (proposal Phase I, step 3)

All of the above still works from tokens. A rustc driver that runs after type checking (on THIR or
MIR) would know:
- the exact callee of every call;
- which arguments are `&mut`;
- whether a `&self` method uses interior mutability (`Cell`, `RefCell`, `Mutex`, atomics);
- the callee's own effects, transitively, as in the MOD/REF analyses that ReSynchronizer computes
  for JavaScript.

psync would keep the macro as the user interface and the code generator. The driver would refine
the graph and fail the build when the macro's token-level guess was too optimistic.

**Status: built.** [`cargo psync check`](./check.md) is this driver. It resolves callees,
summarizes effects through function bodies and across crates, and reports conflicts, speculative
writes and shared interior-mutable state in the generated code.
[`cargo psync build`](./facts.md) feeds its facts back into the macro, which then schedules with
them. It also resolves `dyn` calls by link-time class-hierarchy analysis and treats explicit panics
as exits. Per-argument writes for plain calls are in (see below); still open: the same for methods,
and interior mutability as an effect rather than a note.

**Design: which parameter a callee writes through.** Today the macro judges a call from its tokens
alone. In `fill(&mut a, &b, h)`, where `h` is a `&mut` handle, it counts `a` and `h` as written and
`b` as read. The test `every_mut_argument_and_passed_handle_is_written` in `psync-graph/src/access.rs`
pins this rule. The rule is sound, but too strong: a `fill` that only reads `h` still orders every
later use of `h` after the call.

Facts now carry one more column. A fact's `on_arg` column says which argument an effect's
*target* comes from; the new column, `writes_args`, lists the parameters whose memory the callee
may write (`0,2`; empty means none; a missing column means "unknown"). `psync-driver` computes it
from the callee's MIR, for local functions it can resolve. Parameter `j` counts as *not* written
only if every use of `_j` reads: a `Copy` read or a shared reborrow under `*_j`, of a type with no
interior mutability. An assignment through `*_j`, a `&mut` reborrow, or passing `_j` to any other
call counts as a write, so the column errs toward "written". When two builds disagree, the union
wins, and an unknown build makes the whole column unknown.

The macro then narrows its write set by the column, under three rules:

- it applies only to a plain call `f(..)` whose fact is present and not `opaque`; methods and
  path calls (`m::f(..)`) keep the token rule for now;
- an argument `k` outside the column that is exactly `&mut place` is read as `&place`, and a handle
  passed whole is read; any other argument is scanned as before;
- it may remove a write, never add one: a shared borrow `&b` stays a read.

Two tests pin this. `facts_narrow_mut_arguments_to_the_written_parameters` in
`psync-graph/src/access.rs` gives `fill` a fact naming only parameter 0, and checks that `&mut d`
and the handle `h` become reads while `&mut a` stays a write. A mutant that ignores the column
fails it. The psync-check fixture `mutargs` checks the driver's side: `peek(&mut Tally)`, which only
reads, gets an empty column, `bump(&mut Tally)` gets `0`, and `pair(u64, &Cell<u64>)` gets `1`.

Lean checks the narrowing step itself. In `verify/Schedule.lean`, `narrow_covers` shows that when a
callee's real writes lie in both the token rule's set $W$ and the column's set $F$, the set
$W \cap F$ still holds every one of them and never grows past $W$. `narrow_keeps_conflicts` lifts
this to pairs: if the narrowed footprints of two calls are independent, the calls really are, so no
real conflict is lost. The premise "real writes lie in `writes_args`" is what the driver's MIR pass
must make true. The theorem assumes it; the tests and the fixture above check it.

**Exercise.** Why must a `&mut u32` parameter that the callee only reads still count as written
when the callee passes it on to another function? (Hint: the driver does not follow callees.)

## 9. A machine-checked argument

The correctness argument is small enough to formalize. Model a region as statements with
read/write sets over variables and effect targets, plus an exit flag. Then prove in Lean that every
schedule which
- respects def-use and conflict edges,
- never starts a write before the exits preceding it, and
- replays exits in program order

produces the same final variable state, the same exit, and the same per-target sequence of effects
as sequential execution. The proof needs commutation axioms for non-conflicting effects, which are
exactly the assumptions this chapter lists. Formalizing it would turn "Assumed by you" in
[What is checked, what is assumed](../internals/soundness.md) into the precise hypotheses of a
theorem.

**Status: the scheduling part is proven.** `verify/Schedule.lean` proves commutation, the
correctness of every level's join under any interleaving, the correctness of the whole schedule,
equivalence with program order for reorderings past independent operations, and the harmlessness
of read-only speculation, and early-exit replay (`replay_correct`: recording every outcome and
replaying the first exit in program order gives the sequential state and exit). Modeling the
replay found a real bug: an exit was replayed before an earlier statement in a later level had
run. Fixed, with a test.

**The outside world is modelled too.** `verify/World.lean` adds a server, as a labelled transition
system, and proves that the schedule preserves the server's state and every response, relative to
a commutativity specification. It also proves that psync's built-in rule is such a specification,
and that the rule is unsound for a server whose reads change state
([What psync guarantees about the outside world](./world.md)).

**Schedules are certified.** psync writes a certificate per concurrent region, and a Lean checker,
proven sound, accepts or rejects it; CI checks all of the repository's schedules
([Certified schedules](./certificates.md)). The checker's hypothesis, that footprints are right,
is proved for a fragment of MIR with cross-function summaries (`verify/Footprint.lean`), and
`hindB` decides it for a generated certificate against compiled statements
([the route](./certificates.md#the-route)): three of the 52 are tied to compiled code so far
(below).
The certificates' places include what the driver finds the callees do, hidden state included
(statics, thread-locals, cells and locks behind references): 32 are proved, 25 of them with state
marked observed hidden, and the 18 in the driver fixture are refuted (four of them only because
two spellings may name one file; they are proved under `files = "distinct"`)
([Hidden state](./certificates.md#hidden-state-statics-thread-locals-and-cells)). Three are tied to
compiled code through Charon: c31 and c35 proved under `files = "distinct"`, c32's tokens-only
certificate refuted.
Specifications for HTTP, the Kubernetes API and S3 are proved
([What psync guarantees about the outside world](./world.md#specifications-for-http-s3-and-kubernetes)),
and `scripts/spec-check` checks recorded request logs against them. Other clients are covered by
`verify/Shared.lean` (overlapping calls on one service is observable) and `verify/Snapshot.lean`
(snapshot regions refine the sequential program). Next: certificates for prefetched loops and
exits.

## 10. Branches on several cores

**Problem.** The code `#[psync::graph]` generates joins its chains inside one task. Once the waits
overlap, the CPU work in the chains runs on one core. In kube-rs's `get_all`
([Patterns and pitfalls](../guide/patterns.md)), Amdahl's law predicted 10.4–11.5× and the
measurement was 5.0–9.2×. Every response arrived at once, and decoding them took one core.

**Where that CPU work is.** In `get_all` it is inside the awaited future. `api.list(..)` decodes
the JSON before it returns. So running the statements *after* the awaits on threads, the way
[Phase II](../phase2/using.md) runs synchronous jobs with `par_run`, would not help here. Each
item's future has to be polled on another thread.

**Why psync cannot simply spawn.** Three ways were considered:

- **Spawn the chain as a task.** A task must be `'static`, and the chains borrow from the function:
  `client`, `discovery`, and `ar` and `caps` from the group being walked. The macro sees tokens,
  not types, so it cannot tell which chains would compile. Spawning every chain would break the
  build of most rewritten functions.
- **Scoped spawning that waits in `Drop`.** The function's future borrows the spawned tasks'
  data, and its `Drop` waits for them. This is unsound, because a future can be leaked
  (`mem::forget(Box::pin(f))`) without running `Drop`, and the borrowed data is then freed while
  the tasks still use it. Libraries such as `async-scoped` mark this `unsafe` for that reason.
- **Block the current thread and poll the chains on psync's workers** (sound, like `par_run`).
  The chains' I/O needs the user's runtime. hyper registers its sockets with the tokio reactor of
  the thread that polls it, and psync's workers have none. It would also block a runtime worker
  for the whole join.

**What would work.** An opt-in that names the user's spawner,
`#[psync::graph(spawn = my_spawn)]` with `fn my_spawn<F: Future + Send + 'static>(f: F) -> impl
Future<Output = F::Output>`, and a statement or loop hint that asks for it. The programmer then
makes that chain `'static` (owned clones instead of borrows), and the compiler checks it. Exits,
panics and results would come back through the same slots as today. **Cost.** psync's generated
code depends on a runtime the user picks. For loops, item bodies must be written to own their data.

**Status.** Not built. The choice of interface (an option naming a spawner, or a feature for
tokio) is open.

## Priorities

| Step | Closes | Effort |
|---|---|---|
| 1. runtime target checks (built for files, URLs and Redis keys: loops and straight-line code) | the duplicate-item assumption, computed paths | small: other domains, Phase II, the checker next |
| 3. effect sanitizer (middleware + differential traces) | everything the static model misses, in tests | medium |
| 2. type-checked effect contracts | lying names | medium, ongoing per ecosystem |
| 4. HTTP semantics | coarse service conflicts | small |
| 7. processes and cwd | over-conservative processes; cwd hazard | small |
| 5. staged writes, 6. cancellation | wasted work, writes waiting on exits | medium to large |
| 8. compiler driver (built: `cargo psync check`, `build`, `fix`; per-argument effects for synchronous helpers; synchronous levels checked) | the token-level foundation | per-argument effects also through `async fn` coroutines; exit positions in the checker; control dependence, data edges, the macro's joins and loop summaries per async body (`cargo psync pdg`); hidden state (statics, thread-locals, cells behind references) in summaries and facts, `shared-state` findings; reliance on other clients reported (`shared-world`); next: paths computed by `join` in MIR; async closures |
| 9. Lean model (scheduling built: `verify/Schedule.lean`) | the token-level foundation | exit replay, the server model, certified schedules and footprint soundness (with real compiler output through Charon) built; `hind` decided against compiled statements (`hindB`); certificates list the driver's facts, hidden state included (36 of 57 proved, 25 of them but for observed state; 21 in the fixture refuted, 4 of them proved under `files = "distinct"`), and c31 and c35 proved against compiled code through Charon under that premise (c32's tokens-only certificate refuted) |

## What you can now decide yourself

- Which gap a proposed change closes, and what it costs, before building it.
- How much of an item is already built: its status, or the note at its head, says so; an item
  with neither is not started.
- Which of the two properties (same exits, same effects) a change strengthens.

## Where to start reading

- Ralf Jung, Jacques-Henri Jourdan, Robbert Krebbers and Derek Dreyer, *RustBelt: securing the foundations of the Rust programming language*, POPL 2018: what Rust's types guarantee.
- Vytautas Astrauskas, Peter Müller, Federico Poli and Alexander Summers, *Leveraging Rust types for modular specification and verification*, OOPSLA 2019: verifying Rust through its types.
- H. T. Kung and John T. Robinson, *On optimistic methods for concurrency control*, ACM TODS, 1981: the concurrency control behind snapshot regions.

Forward from Prusti, Rust verifiers that work on MIR; forward from Kung and Robinson, Block-STM.
