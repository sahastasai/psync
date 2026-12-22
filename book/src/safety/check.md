# Checking rewrites: `cargo psync check`

`#[psync::graph]` sees only the tokens of the function it rewrites. When it meets
`warm().await` or `session.get_token().await`, it can only go by the name or by what you
declared. `warm` has no verb, so psync orders it, unless the function declares it a read
(`calls = read`, `effects(read(warm))`). `get_token` starts with `get`, so it reads. If their
bodies write files, the macro cannot know that the declaration or the name is wrong.

`cargo psync check` reads those bodies. It runs the compiler with a custom driver, the way
`cargo clippy` does, that sees the program after type checking. It computes what every function
does to the outside world and compares that with the concurrency the macro generated.

```sh
cargo psync check            # warnings, like clippy's
cargo psync check --deny     # findings are errors (exit status 1), for CI
cargo psync check --notes    # also output order, shared Cell/RefCell/Mutex state, cancellation
cargo psync summaries        # what each function was found to do
cargo psync pdg guarded      # its calls and awaits, and the branches that decide them
```

It does not change the rewrite. It tells you where the rewrite is wrong, so you can fix it with a
hint (`#[psync::seq]`, `#[psync::speculate]`, `effects(..)`).

## Definitions

- A **compiler driver** is a program that runs rustc with extra passes: `psync-driver` adds one
  that reads each function's MIR, as `cargo clippy` adds lints.
- A **marker** is a call in the generated code that does nothing at run time and tells the
  driver what the macro assumed: which chains run together, where each may exit, which chain a
  gate waits on.
- A **finding** is what the check reports on one function: a warning where the schedule may be
  wrong, a note where it relies on a stated premise.
- A **premise** is an assumption the check accepts only when it is declared, and then names in a
  note: P11a for services, `files = "distinct"` for files.

## An example

`tests/fixtures/hidden` in `psync-check` is a workspace whose rewrites look safe from their tokens:

```rust,ignore
async fn warm() -> std::io::Result<()> {          // no verb: declared to read, below
    std::fs::write("cache.json", b"{}")
}
async fn load() -> std::io::Result<String> {
    std::fs::read_to_string("cache.json")
}

#[graph(calls = read)]                             // "these helpers only read"
pub async fn start() -> Result<String, Error> {
    warm().await?;                                 // so these two run concurrently
    let s = load().await?;
    Ok(s)
}
```

`cargo psync check` reports:

```text
warning: psync runs this concurrently with other work that has a conflicting effect: this does
         `read file "cache.json"` (via load -> std::fs::read_to_string), the other does
         `write file "cache.json"` (via warm -> std::fs::write)
  --> app/src/lib.rs:24:20
   |
24 |     let s = load().await?;
   |                    ^^^^^
   |
note: the conflicting effect
  --> app/src/lib.rs:23:12
   |
23 |     warm().await?;
   |            ^^^^^
   = note: in the code `#[psync::graph]` generated for `start`
```

The fixture has 22 annotated functions, most of them hiding something different. Among the
other findings of the same run, the first three:

- `session.get_token()` writes a file although its name reads. psync starts it before `check()?`
  has succeeded (`speculative-write`):

  ```text
  warning: psync starts this before knowing whether an earlier statement exits early, and it does
           `write file "token"` (via Session::get_token -> std::fs::write); ...
    --> app/src/lib.rs:43:27
  note: the earlier work that may exit
    --> app/src/lib.rs:42:5
     |
  42 |     s.check().await?;
  ```

- A prefetched loop calls `helpers::stamp(&d).await?`, a function in *another crate* whose name
  says nothing. Its summary, written when the driver compiled `helpers`, shows a file write. The
  loop can end early at the `?` (`loop-speculative-write`):

  ```text
  warning: psync runs this loop's prefix for every item before the loop body runs, and the body
           can end the loop early, but the prefix does `write file`
           (via helpers::stamp -> std::fs::write). ...
    --> app/src/lib.rs:51:9
     |
  51 |         helpers::stamp(&d).await?;
  ```

- `shared`: two concurrent chains both call `bump(log, ..)`, which pushes onto the
  `&RefCell<Vec<u32>>` it is given. Their updates now interleave (`shared-state`, a warning; with
  `--notes` also the older `interior-mutability` note for the captured `RefCell`).

Others come from cases explained elsewhere in the book:

| Function | Finding | Explained in |
|---|---|---|
| `snapshot` | `conflict`: a `dyn Store` call writes `store.db`, which the next call reads | [Dynamic dispatch](../foundations/dispatch.md) |
| `tour` | `conflict`: `visit` writes `walk.log` through mutual recursion with `walk` | [Effects and summaries](../foundations/effects.md) |
| `release` | `conflict`: `fs::copy` writes its second path, `site.html` | [Adding an effect rule](../contributing/effect-rule.md) |
| `boot` | `speculative-write`: a write starts before a call that may panic (`unwrap`) | [Adding a check](../contributing/check.md) |
| `gated::read_then_log` | `conflict`: a helper writes a file next to two gated chains, and the gate does not compare it | [What it does not check](#what-it-does-not-check) |
| `walk_then_read`, `stash_both`, `keep_both`, `stash_tail` | `conflict`: two differently spelled paths, one written, that no gate compares | [Two spellings, one file](#two-spellings-one-file) |

Four more plant hidden state, each touched by two statements that psync runs on two threads:
`counted` (a static atomic), `journaled` (a static `Mutex`), `nested` (a `thread_local!`) and
`appended` (a `Mutex` behind a reference). Each gets a `shared-state` warning that names the state
(``write state `app::HITS` ``, ``write state behind parameter 0``).

Functions with nothing to report get no finding: `gated::read_then_write`'s two paths are
compared at run time, `hit_and_miss` touches two
different statics, and `probed` bumps a counter marked `#[psync::observed]` (state measured on
purpose, see [Observed state](./certificates.md#observed-state)). `sizes` reads two files nobody
writes, through two free functions declared `calls = read`, so its only finding is a note: they
are unnamed services run at once, which relies on premise P11a ([The shared
world](./shared-world.md)). The test (`psync-check/tests/fixture.rs`) checks each finding and the
total.

## Two spellings, one file

`stash("a.json", ..)` next to `stash("b.json", ..)` writes two files, if `a.json` and `b.json` are
two files. A hard link, a symlink, `..` or a bind mount can make them one, and nothing in the
source can rule that out. So the check takes a path for what it names, not for how it is spelled:

- **By default, differently spelled paths may name one file.** Two chains that touch two such
  paths, one writing, conflict. The report says so: "the paths differ, but may name one file (a
  link, `..`)". Paths that are equal, or a directory and a file in it, conflict as before.
- **A run-time gate settles it.** Where the macro sees the paths (a direct `std::fs` call, or the
  path a statement passes to a helper, with the compiler's facts), it compares the two files at
  run time, by identity, and orders the chains when they are one file. Those pairs are not
  reported. "The path a statement passes" means exactly the argument: a helper that writes
  `p.join("x")` is not keyed on `p`, since comparing two `p`s decides `p/x` only for a relative
  `x` without `..`. A path that a callee names out of sight (`walk` writes `walk.log`) has no
  gate. `passed_paths_are_gated_at_run_time` runs the gate: a helper `log(p)` called on one
  file through a symlink and through `a/../a/x` runs in order and loses no line, and on two
  files overlaps. With the gate's comparison removed, it fails.
- **`files = "distinct"` in `psync.toml` is the premise, stated.** It says that, in this project,
  differently spelled paths name different files. The check then accepts those pairs, and prints
  a note for each instead: "relies on: distinct paths name distinct files". Under `consistency =
  "strict"` the premise is refused and the pairs are conflicts again.

The certificates use the same rule, so the two agree by construction
([What the facts do not see](./certificates.md#two-spellings-in-the-certificates)):
`psync-check/tests/fixture.rs` runs both on the fixture, by default and with the premise, and
requires the same verdict for every certified function. In the fixture, `walk_then_read`,
`stash_both`, `keep_both` and `stash_tail` are refuted by default and proved under the premise.

## Walkthrough: check, fix, build

A small crate, from scratch. One helper's name hides a file write:

```rust,ignore
async fn refresh() -> io::Result<()> { std::fs::write("cache.json", b"{}") }
async fn load() -> io::Result<String> { std::fs::read_to_string("cache.json") }
async fn motd() -> io::Result<String> { std::fs::read_to_string("motd.txt") }

#[graph(calls = read)]
pub async fn start() -> io::Result<(String, String)> {
    refresh().await?;
    let cache = load().await?;
    let banner = motd().await?;
    Ok((cache, banner))
}
```

From tokens, `refresh`, `load` and `motd` say nothing, and psync would keep them in order. But
the function declares them all reads (`calls = read`), so the macro runs all three at once. The
declaration is wrong for `refresh`, and nothing in the tokens shows it.

**1. `cargo psync check`** compiles the crate with the driver and reports what the schedule got
wrong:

```text
warning: psync runs this concurrently with other work that has a conflicting effect: this does
         `read file "cache.json"` (via load -> std::fs::read_to_string), the other does
         `write file "cache.json"` (via refresh -> std::fs::write)
warning: psync runs this concurrently with other work that has a conflicting effect: this does
         `read file "motd.txt"` (via motd -> std::fs::read_to_string), the other does
         `write file "cache.json"` (via refresh -> std::fs::write); the paths differ, but may
         name one file (a link, `..`): order them, or declare `files = "distinct"` in psync.toml
psync check: 1 concurrent level(s) and 0 prefetched loop(s) checked in 1 crate(s): 2 warning(s), 0 note(s)
```

The second warning is [two spellings, one file](#two-spellings-one-file): `motd.txt` could be a
link to `cache.json`. (On a first run a warning can appear twice: the driver checks, links the
summaries, and checks again. The summary line counts each finding once.)

**2a. `cargo psync fix`** inserts one `#[psync::seq]` per warning:

```diff
     refresh().await?;
+    #[psync::seq]
     let cache = load().await?;
+    #[psync::seq]
     let banner = motd().await?;
```

Run `check` again and it reports nothing concurrent at all: each `seq` statement is a barrier.
`fix` is the smallest edit that is certainly safe, not the fastest one.

**2b. `cargo psync build`**, on the original code, does better. It hands the macro the compiler's
facts, and the macro schedules with them. With `#[graph(explain)]`:

```text
psync::graph `start`:
  region 0:
    n0: refresh()? [await] {write file `"cache.json"` (refresh, per the compiler)}
    n1: cache = load()? [await] {read file `"cache.json"` (load, per the compiler)}
    n2: banner = motd()? [await] {read file `"motd.txt"` (motd, per the compiler)}
    n0 -> n1 (write file `"cache.json"` (refresh, per the compiler) vs read file `"cache.json"` (load, per the compiler))
    n0 -> n2 (write file `"cache.json"` (refresh, per the compiler) vs read file `"motd.txt"` (motd, per the compiler))
    level 0: n0
    level 1: n1 || n2
psync build (with compiler facts): 1 concurrent level(s) and 0 prefetched loop(s) checked in 1 crate(s): 0 warning(s), 0 note(s)
```

`load` and `motd` wait for `refresh`, then run together. No hint in the source, and the check of
the new schedule finds nothing. Use `build` (and `check --facts` in CI) when you can, and `fix`
when the code must also be right under a plain `cargo build`.

Findings are kept per crate between runs, so running `check` again without changing anything, or
`fix` straight after `check`, sees the same findings. (Before this was fixed, a second run reported
"0 warning(s)" for a crate cargo did not recompile, and `--deny` passed.)

## How it works

### 1. Markers in the generated code

The macro now tags what it made concurrent. Each chain of a concurrent level is wrapped in
`maybe_done_at::<LEVEL, ORDER, LAST, EXITS, EXIT_AT, SPEC, INDEP, _>(async { .. })` instead of
`maybe_done`, and
each prefetched loop prefix in `over_at::<LOOP, TERMINATES, SPEC, INDEP, ..>`. The const
generics record what the macro assumed:
- `LEVEL`: which join the chain belongs to. It is numbered from 1 within each annotated function, in
  the order the macro emits joins, so it is not an index into the report's `levels`. The driver only compares it: chains with the same `LEVEL` run concurrently;
- `ORDER` and `LAST`: the positions of the chain's first and last statements in its block;
- whether it may exit early, and `EXIT_AT`, the position of its first statement that may. A write
  in chain Y is speculative when another chain X may exit at a statement before Y's last one:
  sequential code would have left before running it. Chains are interleaved in program order, so
  X need not start first. A chain whose callees may panic may leave from its first statement;
- whether it carries `#[psync::speculate]` or `#[psync::independent]`;
- for loops, whether the body can end the loop.

A synchronous level's jobs are wrapped the same way, in `job_at::<..>(|| ..)`. A chain behind a
gate also calls `gated_by::<ON, PAIRS>()`: the chain it waits on, and how many pairs of targets
the gate compares (at least one; the driver ignores a marker with none).

The wrappers are `#[inline(always)]` calls to the old helpers, so they cost nothing at run time.

### 2. Effect summaries from MIR

`psync-driver` is rustc with one extra step after analysis. For every function of the crate it
walks the optimized MIR and classifies every call:

| Callee | How it is classified |
|---|---|
| `std`, `core`, `alloc`, `tokio`, `async-std`, `smol`, `fs-err` | by path: `fs::write`, `File::create` and `<File as Write>::write_all` write files; `fs::read_to_string` reads; `fs::copy(from, to)` reads `from` and writes `to`, and `rename`, `hard_link` and `symlink` write both paths; `net` sends and receives; `process::Command::output` runs a process; `env::set_var` writes the environment; `println!` writes standard output (in order) |
| a function in the same crate | its body, recursively, including the closures and coroutines it creates (an `async fn`'s body is a coroutine). Recursive functions are solved together: each strongly connected component of the call graph is iterated to a fixed point, so every member of a cycle gets the effects of the whole cycle ([Effects and summaries](../foundations/effects.md)) |
| an `async` function (or one returning a future) in a crates.io or git crate, named with a verb (`delete_object`, `list`), called from your workspace | the verb, as the macro does for awaited calls. The domain is the type or module the function belongs to (`kube::Api::<K>`), not a variable name. A type is not a resource: two of them (sea_orm's `DatabaseConnection` and sqlx's `Query`) may reach one server, so every such domain may be any other. Only resources of the process (standard output, the `log` facade, tasks, channels) are told apart from them. What runs after a send or spawn is not: unless the spawned body is in your code, it may reach any of them, and any file or state of the program as well |
| any other function of another crate | that crate's summary, written when the driver compiled it (no entry: no effects) |
| a function pointer, or `dyn` without a summary | *opaque*: listed by `cargo psync summaries --all` |

Names count only at the boundary between your code and a published API. Inside crates from
crates.io or git, verbs are not used at all. A library's summary keeps only the real I/O it reaches:
files, the environment, processes and output. Socket traffic is left out, because at that level
every request, a `GET` included, is a socket write. Your workspace crates, including path
dependencies, are summarized fully, and calls between them follow the callee's body, never its name.
Verbs also apply only to calls that return a future, as the macro applies them only to awaited
calls: `HashMap::insert` and `Serializer::append_pair` are not I/O. Blocking clients
(`reqwest::blocking`, synchronous database drivers) are therefore judged by their bodies' real I/O
only. Without these rules, in-memory operations look like service writes:
`HeaderMap::try_append` ("append"), `tracing`'s `set_interest` ("set") and flatbuffers'
`run_verifier` ("run"). The first runs on kube-rs and DataFusion reported exactly these.

Calls are resolved exactly: a trait method call resolves to the impl that runs, whenever the types
are known. File paths that are string literals are kept as targets, so `"a.txt"` and `"b.txt"` do
not conflict. Each effect remembers the chain of calls that leads to it (`via warm ->
std::fs::write`).

Summaries are written to `target/psync/summaries/<crate>-<id>.json` for every crate in the build,
dependencies included. Crates are compiled in dependency order, so a crate's callees in other
crates already have summaries when it is analyzed; each crate reads only the files of the crates it
depends on. A caller's chain is its callee's with one more call in front, so chains share their
tails, in memory and in the file, which writes each distinct tail once (a table of calls at the
top of the file).

### 3. Checks

For every function with markers, the driver groups the chains of each level and compares them in
program order:

| Finding | When |
|---|---|
| `conflict` | two chains of one level have conflicting effects: same domain, one writes, targets may be the same, and neither is `independent` |
| `speculative-write` | a chain writes, another chain of the same level may exit at a statement before the writer's last one (a `?`, `return`, `break` or `continue`, or, from any of its statements, a callee that panics explicitly: `unwrap`, `expect`, `panic!`, `assert!`, `unreachable!`, `todo!`), and the writer is not `speculate` |
| `loop-speculative-write` | a prefetched prefix writes, the body can end the loop, and the loop is not `speculate` |
| `loop-prefix-conflict` | a prefetched prefix writes an object that is the same for every item, through any callee: a constant target (`fs::write("log", ..)`) or a workspace `static`. The items' prefixes run at once, so their writes race. A target the summary cannot name is taken to depend on the item, as the macro takes it ([Writes across iterations](./effects.md#writes-across-iterations)) |
| `shared-state` | two chains of one level touch the same hidden state, one writing: a `static` or `thread_local!` of the workspace, reached through any callee, or a cell, lock or atomic behind references that hold the same variable of the annotated function (or a reference the driver cannot follow, which may be any state). `#[psync::observed]` statics and `observe(x)` bindings are skipped, and `independent` does not cover hidden state ([Hidden state](./certificates.md#hidden-state-statics-thread-locals-and-cells)) |
| `thread` | a synchronous level runs a chain that reaches a `thread_local!` (through any callee, in any crate) on a pool thread, that is, not as its first job: there it sees that thread's copy. A key marked `#[psync::observed]` is skipped ([Synchronous code](../phase2/using.md)) |
| `interior-mutability` (note) | two chains capture the same variable whose type, behind references, `Rc`, `Arc` or `Box`, is a `Cell`, `RefCell`, `OnceCell`, `Mutex`, `RwLock` or atomic |
| `output-order` (note) | two chains both print |
| `cancellation` (note) | two or more chains of one level write (outside standard output) in an `async` function: if its future is dropped, each may stop halfway ([Cancellation](../guide/exits.md#cancellation-timeouts-and-select)) |

Every finding the driver reports is one the macro could not see. When the macro *does* recognize
a conflict, it does not put the two chains in one level at all.

## On real code

On the kube-rs and DataFusion benchmark branches (11 annotated functions: 6 concurrent levels and 7
prefetched loops), compiling every dependency through the driver from scratch takes 36 s
(kube-rs) and 52 s (DataFusion) on 16 cores. Both report no warnings. kube-rs gets one note:
`dynamic_api`'s `main` runs `tracing_subscriber::fmt::init()`, which may print to stderr,
concurrently with `Client::try_default()`, which may run a credential plugin process.

The first versions of the driver reported 12 false warnings on these branches. They came from
reading verbs inside libraries (`tower::Service::call`, `HeaderMap::try_append`, `tracing`'s
`set_interest`), from synchronous in-memory calls (`hashbrown::HashMap::insert`), and from treating
`Metadata::is_dir` and `File::seek` as file writes. The rules above remove them, and the fixture
test keeps the real findings.

## Installing

`psync-check` links rustc's internal crates, so it builds with a pinned nightly. Its
`rust-toolchain.toml` selects that toolchain automatically. The crate is not part of psync's
workspace, so the stable build of psync is unaffected.

```sh
cd psync-check
cargo install --path . --locked     # installs cargo-psync and psync-driver
cd /your/project
cargo psync check
```

`cargo psync` runs `cargo check` in a separate target directory (`target/psync`), with
`psync-driver` as `RUSTC_WRAPPER`. Your normal build is untouched. The whole build is compiled by
the pinned nightly, the same way `cargo clippy` compiles it with clippy's.

Like any `cargo check`, an unchanged crate is not recompiled, and cargo replays its earlier
warnings. The findings summary covers only crates recompiled in this run.

## What it does not check

- **Targets computed at run time.** `fs::write(&path)` writes "some file". Two such writes
  conflict, even when the paths differ at run time. The macro can run them concurrently with
  a gate that orders them when the paths overlap
  ([Paths compared at run time](../internals/schedule.md#paths-compared-at-run-time)). The gated
  chain carries a `gated_by::<ON, PAIRS>()` marker (`PAIRS`, the pairs compared, at least one), so
  the driver knows the pair is gated and does not
  report the file calls the gate compares: calls into an `fs` module made by the chain itself,
  and, with the facts, a helper's write to the path the statement passes it. A file a function
  names itself (`note(dst)` writes `dst.with_extension("log")`) is not compared by the gate, and
  is still a conflict. The fixture has both cases: `gated::read_then_write`
  (no finding) and `gated::read_then_log` (a conflict through the helper).
- **Loop items naming different objects.** The macro assumes that targets computed from the loop
  item differ between iterations. For files whose path it can evaluate ahead, the generated code
  checks this at run time instead ([Loop rewriting](../internals/loops.md#checking-per-item-files)).
  Other targets are still assumed.
- **Calls it cannot see through**: function pointers, `dyn` methods of other crates, FFI, drop glue
  (`Drop` impls), and the internals of async runtimes.
- **Verbs of other crates' APIs are still names.** `kube::Api::list` reads because its name says
  so. The driver classifies other crates' I/O by name, not by following them down to the socket:
  at that level, every HTTP request is a write.
- **Panics** count as exits only when they are explicit and in your own code (`unwrap`, `expect`, `panic!`, `assert!`, `unreachable!`, `todo!`). Panics inside libraries, and bounds and overflow checks, are not counted.

## Exercises

Start from the walkthrough crate. The answers come from running `cargo psync check` on each
variant (delete `target/psync` between runs, or cargo replays the last findings).

1. Make `motd` read `"cache.json"` too. How many warnings does `check` report? What schedule does
   `cargo psync build` produce?
2. Instead, add a helper that may panic, and call it first:

   ```rust,ignore
   async fn banner_or_panic() -> String { std::fs::read_to_string("motd.txt").unwrap() }

   #[graph(calls = read)]
   pub async fn start() -> io::Result<(String, String)> {
       let banner = banner_or_panic().await;
       refresh().await?;
       let cache = load().await?;
       Ok((cache, banner))
   }
   ```

   Which findings are there now, and why could the macro not see either?
3. Would `cargo psync fix` on exercise 2 keep any concurrency?
4. A colleague's `refresh` writes the file through a `Box<dyn Fn()>` stored in a struct. What
   does `check` report, and where would you look?

<details>
<summary>Answers</summary>

1. Two warnings, both `conflict`: `load` and `motd` each read the file that `refresh` writes.
   Now the second one is certain, not "may name one file". `build` orders both after `refresh`,
   and they still run together, as in the walkthrough:

   ```text
       n0 -> n1 (write file `"cache.json"` (refresh, per the compiler) vs read file `"cache.json"` (load, per the compiler))
       n0 -> n2 (write file `"cache.json"` (refresh, per the compiler) vs read file `"cache.json"` (motd, per the compiler))
       level 0: n0
       level 1: n1 || n2
   ```

   Then the check of the new schedule reports 0 warnings.
2. Three warnings. The `conflict` between `refresh` and `load`, as before; a `conflict` between
   `refresh` and `banner_or_panic`, whose `motd.txt` may name `cache.json`; and a
   `speculative-write`: ``psync starts this before knowing whether an earlier statement may
   panic, and it does `write file "cache.json"` (via refresh -> std::fs::write)``. Sequential code
   never writes the cache if `banner_or_panic` panics. From tokens, `banner_or_panic().await` has
   no `?`, so the macro takes it for a statement that cannot exit. The `unwrap` is in its body.
3. It inserts two `#[psync::seq]`, one before `refresh` (the speculative write and the
   `motd.txt` conflict) and one before `load` (the `cache.json` conflict). Nothing overlaps any
   more. Here `cargo psync build` ends in the same place:

   ```text
     region 0 (unchanged):
       n0: banner = banner_or_panic() [await] {read file `"motd.txt"` (banner_or_panic, per the compiler)}
       n1: refresh()? [await] {write file `"cache.json"` (refresh, per the compiler)}
       n2: cache = load()? [await] {read file `"cache.json"` (load, per the compiler)}
       n0 -> n1 (write file `"cache.json"` (refresh, per the compiler) vs read file `"motd.txt"` (banner_or_panic, per the compiler))
       n1 -> n2 (write file `"cache.json"` (refresh, per the compiler) vs read file `"cache.json"` (load, per the compiler))
       level 0: n0->n1->n2
   ```

   Every statement waits for the one before it. `build` still has the advantage that the source
   needs no hints, and the schedule follows the code when it changes.
4. Possibly nothing. A call through a function pointer or `dyn` without a summary is *opaque*: the
   driver cannot see what it does, so it reports no effect. `cargo psync summaries --all` lists
   opaque calls. Look there, and declare the effect with `effects(write(refresh))`.

</details>

## What you can now decide yourself

- Whether a rewrite you did not write by hand is right: the check compares it with what every
  callee's body does.
- Which hint fixes a finding: `seq` to keep an order, `speculate` for a write that may run
  early, a declaration where a name misleads.
- Whether a function relies on a premise, and which one: the notes say so, and
  `consistency = "strict"` refuses them.

## Where to start reading

- George Necula, *Translation validation for an optimizing compiler*, PLDI 2000: checking what a compiler produced.
- Zhuohua Li, Jincheng Wang, Mingshen Sun and John C. S. Lui, *MirChecker: detecting bugs in Rust programs via static analysis*, CCS 2021: checking Rust's MIR.
- Al Bessey et al., *A few billion lines of code later: using static analysis to find bugs in the real world*, Communications of the ACM, 2010: what a checker must do to be used.

Forward from Bessey et al., papers on *false positives* in deployed checkers. [The literature, mapped](../literature.md#translation-validation) places this line among the others.
