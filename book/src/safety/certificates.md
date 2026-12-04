# Certified schedules

The theorems of [Proofs](../foundations/proofs.md) and [the outside world](./world.md) are about
*every* schedule that respects independence. They say nothing about whether the macro, on your
function, produced such a schedule. That is a property of about 5,000 lines of Rust (`psync-graph` and `psync-macros`). psync does not
prove the macro correct. It checks each of its outputs instead.

For every region it makes concurrent, psync can write a **certificate**: what each statement may
read and write, and the levels of chains it chose. A small checker in Lean decides whether the
schedule is safe, and the checker itself is proven sound. This is *translation validation*, the
idea CompCert uses for some of its optimizations: rather than trusting the transformer, check each
transformation's result with something small enough to prove.

## Definitions

- A **certificate** lists, for one region psync made concurrent, the places each statement may
  read and write, and the levels of chains psync chose.
- A **place** is a path of names (`n/x`, `p/self/groups`, `w/fs/t/...`); two places overlap when
  one is a prefix of the other, or where either has a **hole**, a segment that stands for any
  text.
- A **footprint** is what a statement really reads and writes. The hypothesis **`hind`** says the
  certificate's places cover the footprints, so that what it calls independent is.
- **Observed state** is state measured on purpose (a test's counter). A certificate proved "but
  for observed state" is equivalent on everything else.
- A **premise certificate** (`cN_files_distinct`) is a certificate under a stated premise, with
  its own theorem, written where the premise changes the verdict.
- **Translation validation** checks each output of a transformer, instead of proving the
  transformer.

## What a certificate says

Every reason psync can give for an edge becomes a **place**, a path of names. Two statements
conflict when one writes a place that the other reads or writes, and places overlap when one is a
prefix of the other:

| Edge reason (`depends`) | Places |
|---|---|
| ``reads `x` ``, ``rebinds `x` ``, ``shadows `x` `` | `n/x`: written where `x` is bound, read where it is mentioned |
| ``writes `self.groups` `` | `p/self/groups`, which overlaps `p/self` |
| an effect conflict | `w/<domain>/t/<target>`: `w/fs/t/` then the characters of `cache.json/`; `w/svc/{named}/api/t/…` for a service named by its receiver `api`; `w/svc/{receiver}/t/…` for a service reached by a free function such as `redis::cmd(..)`. `{named}` and `{receiver}` are holes, so each overlaps every receiver and every service the compiler named by its type, but two different keys of one receiver still differ. A typed service is cut at its class: `w/svc/ext` for any external resource (two API types, sea_orm and sqlx, may reach one database), `w/svc/proc/<class>` for standard output, the `log` facade, the task spawner or a channel kind, and `w/lib/<crate>` for the read that marks a library's opacity, which only unknown calls overlap. An unknown target stops at the domain, and a process or unknown callee at `w` |
| ``may exit before `op` runs`` | `x/i`: written by statement `i` if it may exit, read by later writes |
| `effect order` | `e`: written by every ordinary effect statement |
| hidden state, from the compiler's facts | `h/<crate>/<path>` for a `static` or `thread_local!` (`h/graph/PEAK`); `n/x/$state` for a cell, lock or atomic behind the reference `x`, plus a read of `h/$ref`; `h` alone for state behind a reference the driver could not follow (it overlaps every `h/…`) |

The last row comes from the compiler, not from the tokens: see
[Hidden state](#hidden-state-statics-thread-locals-and-cells) below.

Targets are spelled out character by character. That makes a `format!("m.key.{id}")` prefix
overlap exactly the strings that start with `m.key.`, as psync's own rule says. A placeholder in a
`format!` target is a **hole** segment (the certificate lists which segments are holes). Two
places overlap if they agree until one ends, or if they first differ where either has a hole,
since a hole may stand for any text. Without holes, that is exactly "one is a prefix of the
other". `format!("{dir}/a")` and `format!("{dir}/b")` agree up to `{dir}/` and then differ in
plain characters, so they do not overlap. Where psync's rule
is finer than prefixes (services named by type, ordered writes), the place is cut short, so the
certificate only ever has *more* conflicts than psync. The property test
`certificates_cover_every_edge` checks that over every annotated function in the tests, the driver
fixture and `graph_suite`: each of psync's edges is a conflict between places.

For `profile_page`, with names interned to numbers:

```lean
def profilePage : Cert where
  nodes := [
    { reads := [[20], [30]], writes := [[10]] },         -- user = api.user(..)
    { reads := [[20], [30]], writes := [[11]] },         -- posts
    { reads := [[20], [10], [30]], writes := [[12]] },   -- avatar reads user
    { reads := [[20], [30]], writes := [[13]] } ]        -- friends
  levels := [[[0, 2], [1], [3]]]

theorem profilePage_ok : check profilePage = true := by decide
```

## The checker, and why it is sound

`check` (in `verify/Cert.lean`) asks two questions:

1. Are the chains of each level pairwise independent?
2. Is running the levels' chains one after another a *reordering of the program past independent
   statements only*? It walks the program in order. Each statement must find, scheduled ahead of
   it, only statements independent of it.

`check_sound` proves what a yes means:

> If `check c = true`, then for any meaning of the statements under which the certificate's
> independence is real independence, **every** run of the schedule, in any interleaving of each
> level's chains, ends as the program run in order does.

"Any meaning" includes `World.lean`'s client and server world. So with a sound commutativity
specification, a certified schedule preserves the server's state and every response too.

Lean checks each certificate by `decide`: it runs `check` inside the proof checker and accepts
only if the answer is `true`. A wrong schedule does not compile:

```text
error: Certs.lean:31:38: tactic 'decide' proved that the proposition
  check c1 = true
is false
```

## Running it

```sh
cargo psync check                 # writes target/psync/facts.tsv and target/psync/validated.tsv
cargo run -p psync-graph --features cli --bin psync-cert -- \
    --validated target/psync/validated.tsv --facts target/psync/facts.tsv \
    src/lib.rs > verify/Certs.lean
cd verify && lake build GeneratedCerts
```

`--validated` is required. `cargo psync check` records each region whose compiled code, read back
from MIR, runs the plan the macro embedded: the same levels, the same chains with the same
statements in the same order, and the same gates comparing the same number of pairs. psync-cert
certifies only a region with such a record. Any other region is listed as "not validated, so no
certificate", and psync-cert exits with status 1. A certificate is therefore about the schedule
the build compiles, not only about the one the planner printed.

A gate's pairs are counted from the compiled code, and a pair counts only if each side is the
whole of what that side's job targets. The driver's summaries say which argument of each call is an
effect's target (a file, a URL, a key). A compared value counts in one of two cases:
- it is that argument in its job: the same capture, or the same constant, through moves, copies,
  borrows and derefs;
- it is computed by the same source expression as the argument, on the same captures and
  constants. The macro copies the target's tokens, spans included, into the comparison, so the
  check matches the two by where the expression is written (`format!("{dir}/one")` in
  `speculative_writes`).

A part of a target does not count. Comparing only `y` when the target is `format!("{x}{y}")`
does not decide it: x = "ab", y = "c" and x = "a", y = "bc" name one file. Neither does a value
the job captures but writes only as data, nor a constant that no effect targets. That the
expression evaluates to the same value twice, once in the comparison and once in the job, is a
premise. The macro gates only an expression built from total methods (`TOTAL_METHODS`), on values
not changed in the region.

For Redis keys and HTTP URLs the driver has no model of its own, so it uses the macro's rules on
the compiled job. A key is the argument of the first `.arg(..)` called on what `redis::cmd(..)`
returned. A URL is the argument after a `Method` value in a call named `request`. These rules are
premises (the macro's specs), not something the driver derives. The fixture's `urls::get_then_put`
exercises the URL rule: with the rule off, its gate does not validate.

Mutants show the check works:

| Mutant | Here | Earlier rule |
|---|---|---|
| the gate compares `tag`, which the waiter writes as data (a copy of `gated::read_then_write`) | fails | the first rule (any capture) accepted it |
| the gate compares the literal `"new"` that `read_then_write` writes | fails | the first rule (any constant) accepted it |
| the gate compares only `y` of `Path::new(&format!("{x}{y}"))` (the macro mutated) | fails | the second rule ("built from") accepted it |

That the compiled code runs the plan is tested, not proved. With psync's `trace` feature, each
rewritten region records, as it runs, which statements ran, in which job and in which join. The
job is the one the runtime was polling or running, and the join is the batch of jobs created
together or run by one `par_run`. When an instance has run every statement, the run is compared
with the embedded plan, and a run that differs panics. `scripts/plan-run.sh` (in CI) runs
`tests/graph.rs`, `tests/sync.rs`, `graph_suite` and the driver fixture's `plan_run` example this
way. It fails unless every region in `verify/validated.tsv` ran to its end at least once and
matched. A task that moves to another thread after a region started cannot be traced. Each
statement it runs there is reported as "untraceable here", its run is never compared, and the
script fails. For the runs the tests do not make, rustc's code generation is trusted (P16).

To see what the trace compared, set `PSYNC_TRACE_LOG=FILE` when running a build with the `trace`
feature. Each instance appends one tab-separated line: `same`, `differs` or `ended early`, or
`untraceable here` once per statement run on another thread. The line also gives the function's
`file:line:name` and the plan it was compared with. The driver fixture's example runs this way:
`PSYNC_TRACE_LOG=trace.log cargo run --example plan_run --features trace -- DIR`.

Each certificate's comment names the plan that was validated and lists what it still takes on
trust. Which chains can end the function early is checked. A chain's `?`, `return` or `break`
is recorded as data, and the function replays it after the join. Each replay names the statement
it belongs to (`exit_at`), so `cargo psync check` derives from the compiled code which chains can
exit and at which statement first, and compares that with the plan. A `?` in a chain is not
enough on its own: a hoisted `if` records its `?` and replays it at a later statement. Which nodes
may panic, and which are `speculate`, are read from the tokens (and the compiler's facts), not
from the compiled code. Inside a hoisted `if` or `match`, the order of the statements
is the first occurrence of each one's marker. And plan = run is tested on the suites above, not
proved.

Without `--facts`, the places come from the tokens alone, and a certificate omits whatever the
callees do out of sight. With it, every place the compiler found is added (next section).

`scripts/certify.sh` does this for the repository's own schedules: 57 certificates from the graph
tests, the Phase II tests, the driver fixture and `graph_suite`, checked in a few seconds. Their
facts are committed as `verify/facts.tsv`; `scripts/cert-facts.sh` regenerates them with
`cargo psync check` (it needs psync-check's pinned nightly). The checker is the same for
synchronous code: a level is a set of chains, whether they run as futures or on threads. CI
regenerates the facts and the certificates, fails if either changed without being committed, and
checks the certificates with Lean.

## Certifying a crate: `cargo psync cert`

```sh
cargo psync cert            # in your crate: target/psync/cert/Certs.lean and table.tsv
cargo psync cert --deny     # also fail if any region is not certified
```

`cargo psync cert` runs `cargo psync check`, then certifies each rewritten region of the
workspace on its own. A crate gets no single verdict. Each region is in one of three states:

- **certified**: safe, or safe but for observed state, and qualified. A region is qualified if
  three things hold. It is validated: its compiled code runs its plan (P5). Every call in it is
  decided by the compiler's facts, a declared spec (`effects(..)`, a specs file) or a shipped rule
  (`std::fs`, the Redis tables, HTTP methods, SQL). And its premises are printed in its
  certificate's comment.
- **unsafe**: `check cN = false` with the places found. Exit status 1.
- **not certified**, with the reason: not validated, or a call that a guess decided. A guess is
  any of three things: a name's verb (`fetch_*` reads), an unclassified call taken as a read under `guess`, or
  a call the facts do not describe completely (an opaque `dyn` call, a callee whose body the
  driver could not see).

A prefetched loop qualifies the same way, and its certificate is a `PsyncLoop.LoopCert`
(`verify/LoopCert.lean`). The certificate gives one item's prefix, its rest, and, after fission,
its carried part. In a place, the segment `$item` stands for the current item's own object. The
loop is validated when `cargo psync check` finds, in the compiled code:
- each item's prefix running exactly the planned statements, in order, in the body the bounded
  join runs;
- the join coming before the rests;
- each recorded exit replayed before its item's rest.

`checkLoop` then decides that whatever moves past an earlier item's block is independent of it.
Two `$item` places are different objects. That is premise P3a, distinct items, printed unless the
generated code compares the targets at run time. A loop the compiler's facts would keep in order
is not certified, with their reason. As for a region, state measured on purpose stays in the blocks and is listed
(`lN_observed`). Then `lN_ok` proves `checkLoop (lN.hiding lN_observed)`, and `lN_strict` proves
that the loop is rejected with that state counted.

The driver fixture's `guessed::both` shows why the qualification matters. It awaits two calls on
a `&dyn Remote` that has no implementation in the library. The compiler's facts are opaque, so the
names decide: `fetch_left` and `fetch_right` read, and run at once. The region is validated, and
its certificate checks (`c51_ok`), because the certificate lists only what the names say. A name
can lie, so the region is `not certified: guessed: fetch_left (line 18), fetch_right (line 19)`.
With the qualification removed (a mutant), the row reads `certified: safe, from the compiler's
facts alone`.

`guessed::committed` shows that a guess stays a guess when the macro renames a value. In
`open(ledger, remote.fetch_right().await).commit()`, the awaited value becomes one of psync's own
bindings. `open` and `commit` are still the user's, and `commit` calls the opaque `Ledger`. So the
row lists `commit (no complete fact)`. Only the calls psync itself makes on its own bindings are
left out. A mutant that took any method whose receiver mentions such a binding as psync's own
drops `commit` from the list.

For a crate other than this repository, plan = run is not tested: no suite runs its regions under
psync's `trace` feature. Each certificate's comment says so, and names rustc as trusted (P16).
For this repository, `verify/certified.tsv` is the table, regenerated by `scripts/certify.sh` and
checked by CI. Of its 79 rows, 57 are regions: 34 certified, 21 unsafe (the fixture's planted
schedules, among them `requests::posted`, `chosen` and `queued`, whose HTTP requests the facts make
ordered writes), and `guessed::both` and `guessed::committed` not certified. The other 22 are prefetched loops.
Plan = run is tested for loops as for regions. Under `trace`, each item of the prefixes' bounded
join runs as its own job. When a loop has run every item's turn, its run is compared with its plan:
- every started item's prefix ran its statements in order, in that item's job;
- each item's turn came in order;
- an item's rest started only after its whole prefix.

`scripts/plan-run.sh` wants every certified loop's record, so a certified loop the suites never run
to its end fails CI. The suites run 20 of the 22 loops to their end, 24 runs, all equal to their
plan. A mutant that drops the turn's mark fails them.
- **18 certified** safe but for observed state (the tests' concurrency counters): `lN_ok` on
  `lN.hiding lN_observed`, and `lN_strict`. Among them is `take_then_write`, whose carried part may
  exit. It writes only the item's own bindings and `pending`, a parameter the function owns, which
  dies with that exit (`dead`).
- **Kept in order by the compiler's facts:** `scoped_lock`, `upload_all_speculatively` and
  `sync_dirs` write ahead of an exit or to one object for every item, and `try_min_connections`
  has no work that can run ahead.

### Example: certifying kube-client

> **Measured with psync of 2026-12-01** (main 02e0d11 with the channel and HTTP rules), on
> [kube-rs](https://github.com/kube-rs/kube) at fb0e484 with the annotations from
> [kube-rs and DataFusion](../case-studies/kube-datafusion.md).

That case study annotated four discovery functions of `kube-client`: `Discovery::run`,
`Discovery::run_aggregated`, `ApiGroup::query_apis` and `ApiGroup::query_core`. It measured them
against a real Kubernetes API server. Did the schedules psync generated for them keep the
sequential meaning? `cargo psync cert` answers that, region by region. Run in the workspace on
psync-check's pinned nightly:

```sh
cargo psync cert -p kube-client
```

```text
psync check: 1 concurrent level(s) and 3 prefetched loop(s) checked in 1 crate(s): 8 warning(s), 0 note(s)
psync cert: 0 region(s) certified (0 from the compiler's facts alone, 0 resting on declarations or shipped premises), 1 unsafe, 4 not certified, in 3 file(s)
```

The table, `target/psync/cert/table.tsv`, for the library:

| Function | What | Verdict |
|---|---|---|
| `query_apis` | loop at line 98 | not certified: the facts keep it in order (`list_api_group_resources` writes `channel tokio::sync::mpsc`) |
| `query_core` | loop at line 118 | not certified: the facts keep it in order (`list_core_api_resources`, the same) |
| `run` | loop at line 121 | not certified: the facts keep it in order (`query_apis`, the same) |
| `run_aggregated` | region 0 | unsafe: `list_api_groups_aggregated` and `list_core_api_versions_aggregated` both write the channel, in an order the schedule changes |

The compiler's facts now decide every call; none is guessed. Here is what they say about
`list_api_groups` and the other discovery calls:
- **It reads `HTTP`.** kube-core builds each discovery request with `http::Request::get`. Under
  RFC 9110 a GET does not change the server. A request whose method is set by `.method(..)`, or is
  not a literal GET, HEAD, OPTIONS or TRACE, is an ordered write.
- **It reads the `log` facade's settings** (`Log::enabled`, called through `tracing`'s log
  bridge).
- **It makes an ordered write of a channel.** kube's `Client` sends each request through tower's
  `Buffer`, which hands it over a tokio `mpsc` channel to a worker task. That task, and hyper's
  connection task behind it, are out of the compiler's sight. So the send keeps its order, and is
  never "no effect".

The channel write is what holds the rows back. The loops would send later items' requests before
knowing whether an earlier item ends the loop, and `run_aggregated` overlaps two sends. The facts
cannot show that the order of two GETs on that channel does not matter. Only the receiving task
decides that, and it is not followed yet.

`run` had a second region, which used to certify. It never overlapped two requests: it joined one
request with statements that never wait, which gains nothing, so psync now leaves it as written
and there is nothing to certify. Its certificate, while it existed, rested on the two shipped specs,
both trusted and not checked: RFC 9110 for the GETs, and the `log` facade's contract. So the
summary said `1 region(s) certified (0 from the compiler's facts alone, 1 resting on declarations
or shipped premises)`. `cargo psync cert` counts a certificate as *from the compiler's facts alone*
only when nothing it relies on is declared (`effects(..)`, `calls = ..`) or shipped (RFC 9110,
the `log` facade). The two numbers sit side by side so that the quick one (with declarations)
is never read as the checked one.

A declaration does not change this. With
`#[psync::graph(effects(read(list_api_groups, query_apis, list_core_api_versions, query_core)))]`
on `run`, and the like on the other three, the result was the same as without (measured while
`run`'s second region still certified: 1 certified, 1 unsafe, 5 not certified).
A declaration decides calls whose facts are not complete. These facts are complete, and
they include the channel write. (Before the facts saw through the request path, `tracing`'s log
bridge and a function pointer in `bytes` left them incomplete, and the same declaration certified
all five rows. Those facts did not show the channel write at all.)

The other row is the `dynamic_api` example's loop, which `-p kube-client` does not build. It is
not validated, so it is not certified.

Plan = run is not tested for this crate, since no suite of kube-rs runs under psync's `trace`
feature. So rustc is trusted (P16) to run the compiled code as validated.

## Hidden state: statics, thread-locals and cells

A proc macro cannot see callee bodies, so the places above miss what a callee does to memory
that no argument names. `io` in `tests/graph.rs` bumps thread-local counters, `slow` in
`tests/sync.rs` pushes onto a `Mutex` behind a `&`, and `graph_suite`'s stubs push onto a global
timer queue. `psync-driver` reads the compiled bodies (MIR), so it is where this information comes
from. For every function of the workspace it records, next to file and service effects:

- **a `static` or `thread_local!`** it names, directly or through any callee: written, unless
  the method only reads (`Cell::get`, `load`, `RefCell::borrow`, `RwLock::read`, a `thread_local!`
  `get`). A `static` whose type has no interior mutability cannot change and is left out; a
  `static mut` is always written. A lazy value (`LazyLock`, `LazyCell`) counts as read when
  what it holds cannot change behind `&`, and as written otherwise;
- **a cell, lock or atomic behind a reference** (`Cell`, `RefCell`, `Mutex`, `RwLock`, atomics,
  `OnceCell`/`OnceLock`, `Condvar`, anything whose type is not `Freeze`) that a standard-library
  call changes through `&`. The driver follows the reference back to where it came from: a
  parameter (then the caller substitutes what it passes, as for file paths), a static, or a value
  the function owns (no other statement can reach it, so nothing is recorded). A pointer read from
  inside an object is named by that object: what the `&'static Timers` inside `TIMERS` points to
  is `TIMERS`. When the origin is unknown, the effect is on *any* state.

The facts file gives each call site of a `#[psync::graph]` function these effects, and
`psync-cert` turns them into places: `h/<static path>`, `n/x/$state` when the state is behind
the argument `x` (it overlaps every use of `x`), and `h` for any state. It rounds toward conflict:
a call it cannot follow writes `h`, and an argument that is not a plain binding writes `h` too.

The schedule is still the one the macro builds from the tokens, as `cargo build` compiles it.
`psync-cert` expands each function twice, without the facts (the schedule) and with them (the
extra places), and the certificate's nodes are the union. If the schedule is unsafe with those
places, `psync-cert` fails, and `cargo psync check` reports the pair as `shared-state` (a warning,
an error with `--deny`). `cargo psync build` and `fix` then order the two statements.

### Observed state

Some hidden state is written on purpose to *measure* the schedule. The graph tests count how
many requests are in flight (`PEAK` is 1 in program order and up to 4 concurrently, and the tests
assert both), the Phase II tests log when each call ran, and `graph_suite`'s stubs sleep on a
shared timer. A concurrent schedule changes that state: that is what the tests check. Such state is
marked, and stays in the certificate:

```rust,ignore
thread_local! {
    #[psync::observed]                       // a static or thread-local
    static PEAK: Cell<usize> = const { Cell::new(0) };
}

#[psync::graph(observe(log))]                // the state behind a binding of the function
fn three_downloads(log: &Mutex<Vec<&'static str>>) -> (u32, u32, u32) { .. }
```

For such a certificate `psync-cert` writes two theorems:

```lean
def c15_observed : List Place := [[0, 36, 39]]            -- n/log/$state
theorem c15_ok : check (c15.hiding c15_observed) = true := by decide
theorem c15_strict : check c15 = false := by decide
```

`Cert.hiding` removes the observed places from the nodes. By `check_sound`, the first theorem
says that every run of the schedule ends as the program run in order does *on everything but
the observed state*. The second says, also by `decide`, that counting it the schedule is not
equivalent. That is the honest claim for a test that measures concurrency. Observed state orders
nothing in the macro and is never reported by `cargo psync check`.

### What this changed

All 53 certificates of the time were regenerated with the facts, and no schedule changed. The
certificates as they are now, with the facts:

| | Certificates | Why |
|---|---|---|
| safe as they are | 9: c18, c24, c36, c42, c49–c53 | nothing hidden meets (c36's two paths and c50's two URLs, `get_then_put`, are compared at run time; c53, `two_gets`, sends two literal GETs, reads by RFC 9110; c51, `guessed::both`, and c52, `guessed::committed`, list only what their calls' names say, and are not certified (above); c49, `peek_both`, only reads, and is there so that a chain's first exit is not its first statement) |
| safe but for observed state | 27: c0–c17, c19–c21, c43–c48 | the graph tests' counters (`ACTIVE`, `PEAK`, `TICKS`), the Phase II tests' `log` and their file stub's `IN_FLIGHT` and `PEAK`, the server log of `Store` in `reads_then_one_write` and `get_then_set`, `graph_suite`'s timer (`TIMERS`, `SEQ`), the fixture's `PROBES` |
| unsafe, and proved so (`check cN = false`) | 20: c22, c23, c25–c35, c37–c39, c41, c54–c56 | the fixture's planted effects: the files that `start`, `login`, `snapshot`, `tour`, `release`, `stash_same`, `keep_same` and `read_then_log` write, `boot`'s panic, and the hidden state of `shared`, `counted`, `journaled` and `appended`; four whose two file names no gate compares (`walk_then_read`, `stash_both`, `keep_both`, `stash_tail`, below); and `posted`, `chosen` and `queued`, whose requests are ordered writes (a POST, a method from a variable, a request handed to another task) |
| not certified (number unused) | c40 | `nested`: a statement reaches a `thread_local!`. With the facts it stays on the calling thread, which splits the region, so the region as validated, which runs it on a pool thread, gets no certificate. The fixture's `threads::thread_cache` and `thread_cache_first` are left out the same way, without numbers. The number stays taken so that later ones do not move |

So every certificate lists the places that the driver found its statements touch, and Lean
decides each one: 36 hold outright or but for state marked observed, and the 20 in the fixture
are refuted. (An earlier version expected `speculative_writes`, now c19, to hold as it was; it does not, because
its calls of `slow` push onto the observed `log`.)

### Two spellings in the certificates

Four refutations plant nothing. In c27 (`walk_then_read`), `walk` writes `walk.log` and
`read_notes` reads `notes.txt`; in c31, c33 and c35 (`stash_both`, `keep_both`, `stash_tail`) a
helper writes `a.json` next to `b.json`. Two spellings may name one file (a link, `..`), and only
a run-time gate compares files, by identity. The build (`cargo build`, from the tokens) gates the
file calls it sees in a statement; these files are named by callees, out of its sight, so nothing
compares them. A file place from the facts that is neither gated nor the tokens' own is
therefore cut back to `w/fs`, any file, and Lean refutes the four.

Until this was found, `psync-cert` planned the facts pass's gates as if the build had them (with
the facts, the macro does gate `stash("a.json", ..)`), and c31, c33 and c35 were "proved" for
code that compares nothing. That claimed more than the build does.

Where the premise changes a certificate, `psync-cert` also writes it under the premise `files =
"distinct"` (differently spelled paths are different files), as `cN_files_distinct` with its own
theorem: 14 of them, of which `walk_then_read`, `stash_both`, `keep_both`, `stash_tail` and
`sizes` are proved. `cargo psync check` follows the same rule, and the fixture test requires the
same verdicts from both ([Two spellings, one file](./check.md#two-spellings-one-file)).

The fixture is the one file whose unsafe schedules are expected:
`psync-cert --expect-unsafe psync-check/tests/fixtures/` writes `theorem cN_rejected : check cN
= false` there, and fails on an unsafe schedule anywhere else.

The new fixture functions are the regression tests: a static atomic (`counted`), a static
`Mutex` (`journaled`), a `thread_local!` (`nested`), a `Mutex` behind a reference (`appended`),
each touched by two statements that psync runs on two threads (they are declared
`calls = read`, so that the tokens take the calls for reads). Each is refused three ways:
`cargo psync check` reports `shared-state`, `cargo psync build` orders the two statements, and
Lean refutes the certificate. Two different statics (`hit_and_miss`, c42) stay concurrent and are
proved; two calls that bump an observed counter (`probed`, c43) are proved but for it.

### What the facts do not see

The places are those the driver can see, so the claim is "every place the driver found", not
"every place". Still assumed:

- **Published crates' own state.** Statics of crates from crates.io or git (a runtime's context,
  a logger, a cache) are left out, as their sockets are: the driver assumes they do not change
  what the function computes. psync's own runtime is left out the same way.
- **What the driver cannot follow.** Function pointers, `dyn` methods with no implementation in
  the build, FFI, drop glue and inline assembly. Raw pointers that the driver cannot trace are
  "any state" only when they reach a standard-library call on a non-`Freeze` type; writes
  through a raw pointer by hand are not seen.
- **Aliasing between references.** The state behind `x` is named by the binding `x`. Two
  different bindings are taken to reach different state, unless one is computed from the other in
  the region (then data flow orders them). So two parameters that the caller points at the same
  cell, or a reference parameter that points to a static another statement names directly, are a
  conflict the certificate misses. Only a reference the driver could not follow is "any state"
  (`h`, which every `h/…` and `h/$ref` meets).
- **Generic code.** A summary is computed once for a generic function. State behind a reference
  to a type parameter counts only if the type is a cell, lock or atomic for every instance.
- **The facts are as current as the last `cargo psync check`.** CI regenerates them; locally,
  `scripts/cert-facts.sh` does. A stale fact (the callee's name no longer matches its site) is
  ignored rather than misapplied, which loses places, so CI's diff check is what keeps them.

Building the certificates found one false alarm, and no unsafe schedule. The first version of the
place encoding dropped `format!` targets, and Lean rejected `graph_suite`'s matrix-rust-sdk
`disable` because of it: psync had correctly overlapped a write to `m.secret_storage.key.{id}` with
writes to `m.megolm_backup.v1` and five others. The character encoding fixed it.

## Footprints, proved for a fragment of MIR

`check_sound` assumes that a certificate's places are right: if the certificate says statement 3
writes only `s.a`, then it really does. `verify/Footprint.lean` proves that assumption for a small
language shaped like MIR, the compiler's simplest form of a function
([From MIR to summaries across crates](../internals/compiler.md) explains how psync reads MIR):

- **Places** are a local and a path of fields: `_5.0.1` is field 1 of field 0 of local 5.
- **Statements** assign the result of an operation on places and constants (`_1 = _1 + 1`),
  move a whole struct (`_2 = move _3`), and combine through sequencing, `if`, `while` and calls.
  A call passes places by reference, as `drain(&mut s.a, &mut s.b)` does.
- **A summary** of a function lists the places it may read and write, in terms of its own
  parameters. A caller never looks at the callee's body. It takes the summary and replaces each
  parameter with the argument: `_0` becomes `s.a`. This is how psync's summaries cross crates.
- **The link check** (`Valid`) asks, for every function, whether its summary covers what its body
  does, where the body's calls are again read from summaries. It is one local check per function,
  so it works for recursion and for functions from other crates, and for a finite program it is
  decided by computation (`Program.validB`).

Two theorems follow, for every function and every input, provided the link check passes:

- **Frame.** A statement changes nothing outside the places it may write.
- **Dependence.** What it writes depends only on the places it may read or write. (Writes count
  as reads, because a statement that only sometimes writes `x` leaves the old `x` otherwise.)

Together they make statements with disjoint footprints commute, and `hind_of_cover` turns a
certificate that covers the footprints into exactly the `hind` that `check_sound` needs. The
result, `mir_schedule_sound`, has no assumption left about footprints: if the link check passes,
the certificate covers the summaries, and `check` accepts, then every run of the schedule ends with
the same memory as the sequential program. The file's example is a recursive `drain` called on two
fields of one struct, in one level. Its summary is checked against its own body, and a summary that
forgets one write is rejected.

### From real Rust, through Charon

The fragment is small, but real compiler output fits it. [Charon](https://github.com/AeneasVerif/charon)
extracts a crate's MIR, after borrow checking, as a structured program (LLBC).
`scripts/charon/llbc2lean.py` translates that into the fragment:

- `*x = *x - 1` on a `&mut u64` parameter becomes an assignment to the callee's place `x`;
- `_4 = &mut (*s).a`, and the reborrow `_3 = &mut *_4`, are resolved to the place they borrow,
  `s.a`, as the borrow checker names it;
- a call `drain(move _3, move _5)` becomes `call drain σ`, with `σ` sending `drain`'s
  parameters to `s.a` and `s.b`, and its own locals to a frame region of the caller, one per call
  site;
- an `if` whose branch returns early takes the rest of the block into the other branch.

On the crate in `scripts/charon/drain`, the Rust version of the example above, the script writes
`verify/CharonDrain.lean`. Lean then decides, without trusting the script, that the summaries pass
the link check, that a certificate running both calls of `callers` in one level covers their
footprints, and that `check` accepts it. `mir_schedule_sound` then gives the theorem for the
compiled code. Two red checks show the pipeline can fail. If the second call is changed to
`drain(&mut s.b, &mut s.d)`, Lean rejects the certificate. If `drain`'s summary forgets its write
to `*y`, Lean rejects the link check.

**Aeneas**, built on Charon, goes further: it turns the same LLBC into pure Lean functions, with
each `&mut` replaced by a value passed in and returned (`scripts/charon/aeneas/Drain.lean.txt`):

```lean
def callers (s : S) : Result S := do
  let (i, i1) ← drain s.a s.b
  let (i2, i3) ← drain s.c s.d
  ok { a := i, b := i1, c := i2, d := i3 }
```

There, "the two calls commute" is an ordinary equation, `callers s = callers_swapped s`. It even
shows why psync replays exits in program order: in `Result`, if both calls failed, the two orders
would return different errors. The cost is a second proof world. Aeneas's library needs Lean 4.36
and Mathlib, while `verify/` uses Lean 4.22 and only Lean's core library, and every function needs
its own functional proof. For psync, whose question is only *which places* a call touches,
the footprint route (Charon into the fragment, then `decide`) is the one that scales. Aeneas is
the tool for the rare call whose commutation depends on *values*.

The translation itself is not proved. It is a small script, it stops with an error on anything
outside the fragment (loops, `dyn`, by-value arguments, unwinding), and its output is checked, not
trusted, for everything except its faithfulness to the LLBC.

What the fragment leaves out, and so stays assumed for real Rust:

- **References stored in memory** (`*p` where `p` was computed). The borrow checker is what lets
  psync name the place behind a `&mut`, and it is not modelled.
- **Interior mutability and `unsafe`**, which let a shared reference write.
- **Panics and unwinding.**
- **That real MIR is faithfully translated into the fragment**, and that psync's emitter writes
  certificate places that cover the summaries it computed.

## The generated certificates against compiled code

`CharonDrain.lean` is one crate written for the purpose. The 57 region certificates in `Certs.lean` are
psync's real output for the tests, the driver fixture and `graph_suite`. Four of them are tied to
compiled code so far. This section says why the rest are not yet, and how they will be.

### Deciding `hind`, not comparing names

A certificate names source bindings and paths (`n/a`, `p/self/groups`, `w/fs/t/…`). Compiled code
names MIR locals and fields. Translating one naming into the other would be a second trusted
script. `Footprint.lean` now avoids it: `hindB` takes the certificate as `psync-cert` wrote it and
a list of compiled statements, one per node, and decides that every pair of nodes the certificate
calls independent has disjoint real footprints. That is exactly `check_sound`'s hypothesis `hind`
(`hind_of_hindB`), so `cert_schedule_sound` needs no assumption about footprints: link check,
`hindB` and `check` by `decide`, and every run of the schedule equals the statements in order.
`callers_hindB` checks it on `drain`. `callers_shared_hindB` is the red check: a second call that
shares `s.b` with the first is rejected, though the certificate still calls the nodes independent.

So the claim to prove for each certificate is "its independence is real independence". That is
weaker than "its places equal the real places", and it is what soundness needs.

### What each certificate's statements do

Every node mixes three kinds of places:

- **client places**, `n/x` and `p/a/b`. They are the statement's own bindings and paths. This is
  `Footprint.lean`'s job.
- **world places**, `w/…`. They come from callees: files, services, processes. They belong to
  `World.lean` and its commutativity specification, or, for files, to a model of the file system
  as memory indexed by path.
- **`x/i` and `e`.** They are psync's own encoding of exit order and effect order. They are justified by
  `replay_correct` and `recording_slot`, not by any callee's footprint.

| Certificates | Functions | Can the current pipeline extract them? | Hidden state the certificate now lists |
|---|---|---|---|
| c0–c14 | `tests/graph.rs`: `graph_tree`, `chains`, `first_error_wins`, `exit_after_later_level`, `options`, `shadowing_and_mut`, `early_return`, `awaited_arguments`, `effects_keep_order`, `fresh_pool`, `Aggregated::run`, `reads_then_one_write`, `await_inside_a_binding`, `crossing`, `get_then_set` | No: `async fn` (coroutines). `io` also uses `poll_fn` closures, loops and generics | `io`'s thread-local counters `h/graph/ACTIVE`, `PEAK`, `TICKS` (observed); `logged`'s `RefCell` behind `log` (c3); the `Store` log behind `store` (c11, c14, observed) |
| c15–c21 | `tests/sync.rs`: `three_downloads`, `first_error_wins`, `panic_after_error`, `returns_future`, `speculative_writes`, `read_then_write`, `read_then_write_text` | No: async blocks (c18); `thread::sleep` and `Mutex::lock` have no body, generics, `?` and `expect` (unwinding) | `slow`'s `Mutex` log behind `log`, `n/log/$state` (c15–c17, c19), and the file stub's `IN_FLIGHT` and `PEAK` (c20, c21), all observed |
| c22–c30, c32, c34, c36, c37 | fixture: `start`, `login`, `sizes`, `shared`, `snapshot`, `walk_then_read`, `tour`, `release`, `boot`, `stash_same`, `keep_same`, `gated::read_then_write`, `gated::read_then_log` | No: `async fn`, plus `dyn` (c26), mutual recursion through `Box::pin` (c27, c28), and other crates' functions (c24) | the planted files and the panic, and `shared`'s `RefCell`: refuted, except `sizes` and `gated::read_then_write` |
| c31, c33, c35 | fixture: `stash_both`, `keep_both`, `stash_tail` (refuted; proved under `files = "distinct"`) | c31 and c35: yes, through Charon with models of `fs::write`, `as_ref` and `?` (`verify/CharonFixture.lean`). c33: no, `async fn` | each call's own file, `w/fs/t/a.json/` and so on: they never meet |
| c38–c43 | fixture: `counted`, `journaled`, `nested`, `appended`, `hit_and_miss`, `probed` | Not yet: atomics, `Mutex` and `thread_local!` have no body | `h/app/HITS`, `h/app/JOURNAL`, `h/app/DEPTH`, `n/log/$state`, `h/app/MISSES`, `h/app/PROBES` (observed): c38–c41 refuted |
| c44, c45 | `graph_suite`: `chains.rs`'s `run`, `late_start.rs`'s `fetch_extensions_from_blob_store` (regions; certified since a rewritten loop's join adds no effect of its own) | not tried yet | the suite's timer, `h/graph_suite/runtime/TIMERS` and `SEQ` (observed) |
| c46–c48 | `graph_suite`: `process_show_validators`, `disable`, `check_notifications_allowed` | yes, all three, with `async` erased and the library calls modelled by specs (`verify/CharonSuite.lean`) | the suite's timer, `h/graph_suite/runtime/TIMERS` and `SEQ`, and its call log `TOUCHES` (observed). The world places are more than the stubs touch |
| l1–l10 | `tests/graph.rs`: `fan_out`, `let_else_and_continue`, `Discovery::run`, `deduplicated`, `dedupe_then_upload`, `take_then_write`, `fill_pool`, `guard_then_search`, `nested`, `tail_await_loop` (loops) | all but l4: yes, with the helpers as the macro declares them, `read(io, record)` (`verify/CharonGraph.lean`). Not l4: refuted, as it should be; its items read the cache that other items write, and only `#[psync::independent]` says that is harmless | `ACTIVE`, `PEAK`, `TICKS` (observed) |
| l11–l18 | `graph_suite`: kube-rs's `Discovery::run`, neon's nested loops in `tenant_scan_remote_handler`, `fetch_extensions_from_blob_store`, `check_files_available`, `infer_schema`, `commit`, `route_data` (loops; `verify/CharonChains.lean`, `CharonLate.lean`, `CharonLoops.lean`) | yes, with `async` erased: `loopHindB` on the compiled body (`verify/CharonLoops.lean`) | as c46–c48 |
| c49–c56 | fixture: `peek_both`, `get_then_put`, `guessed::both`, `guessed::committed`, `two_gets`, `posted`, `chosen`, `queued` | No: `async fn` | the services their calls name |

Six are now tied to compiled code: c31 and c35 are proved against it under the premise
`files = "distinct"` (as built, they are refuted), c32 is refuted, and c46, c47 and c48, three
real functions' schedules, are proved under their libraries' specs (see [the route](#the-route)). The others do not fit the fragment yet. What changed is
the other half of `hind`: before, 34 of the 41 certificates omitted real writes, so `hind` was
false for them in the strict sense, and nothing said so. Now every certificate lists the state
the driver found, and Lean decides each one with it (see [What this changed](#what-this-changed)):
the planted fixture cases are refuted, and the tests that measure concurrency are proved
equivalent on everything but the observed state. What remains for each is extraction: showing,
from compiled code, that the places are complete.

### The route

1. **The three synchronous fixture functions** (c31, c32, c35): done.
   `scripts/charon/fixture2lean.py` reads Charon's LLBC of the fixture compiled as written
   (`#[psync::graph]` replaced by a macro that only removes psync's statement attributes), finds
   each node's statements by the source lines `psync-cert --index` records, and writes
   `verify/CharonFixture.lean`. It models what has no body: a string constant is a place of its
   own, `fs::write(p, d)` writes the file `*p.0`, `AsRef::as_ref` is the identity on the
   reference, `Result::and` and the `?` machinery move values, drops do nothing. A string
   constant as a place of its own is, for paths, the premise `files = "distinct"`. So Lean
   decides `hindB` for the premise certificates `c31_files_distinct` and `c35_files_distinct`,
   and `c31_sound_if_files_distinct` and `c35_sound_if_files_distinct` are `cert_schedule_sound`
   for the compiled code: if their two paths name two files, psync's schedules for `stash_both`
   and `stash_tail` equal their statements in order. Without the premise, `c31_rejected` and
   `c35_rejected`. For c32, the certificate from
   the tokens alone (before the facts) is refuted by `hindB` (`c32_tokens_refuted`): both
   compiled calls write `a.json`. With the facts, c32's certificate names that file in both
   nodes, so `hindB` holds, and `check` refutes the schedule instead (`c32_rejected`).
2. **Interior mutability as places.** Done on the certificate side
   ([Hidden state](#hidden-state-statics-thread-locals-and-cells)): statics, thread-locals and
   cells behind references are places, c25 (`shared`) and c38–c41 are refuted, and the tests that
   measure concurrency are proved with their observed state hidden (`Cert.hiding`). Extracting
   it needs models of `Cell::set`, `Mutex::lock` and `LocalKey::with` as writes to such places.
3. **Coroutines, by erasure, and libraries, by specs** (c46–c48): done for matrix-rust-sdk's
   `Recovery::disable`. Charon does not translate coroutines. But awaits only sequence a body,
   so `scripts/charon/erase.py` writes the example with `async` and `.await` removed, on its own
   source lines: the same calls, in the same order. The stand-ins for the library move to a crate
   of their own, so Charon sees them without a body, and a resource spec, in the form psync
   already reads from `psync.toml`, says what each does:

   ```text
   Client::get_account_data = read(target = 0)
   Client::set_account_data = write(target = 0)
   ```

   `scripts/charon/suite2lean.py` models a call by its spec. The service is a place; the target
   argument's text extends it one character at a time, closed by an end mark when the whole text
   is a constant, so two different event types never overlap, and left open for
   `format!("m.secret_storage.key.{key_id}")`, which overlaps every type with that prefix. A
   node's early return writes its own exit slot, as psync's exits do (`Exits.lean`). Lean then
   decides `c47_hindB` and gives `c47_sound`: psync's schedule for the compiled `disable` equals
   its statements in order. Three things made this work, and each is checked rather than
   trusted. Charon nests the rest of a block inside each `?`, so a node is cut by structure. A
   continuation it copies into both arms of an `if let` is kept once. And the red check: with
   `set_account_data = write`, a spec without a target, Lean refutes `hindB`, because then every
   write may touch every key.

   agave's `process_show_validators` (c46) followed with the same scripts: four RPCs, each
   `RpcClient::get_* = read` with no key, so all four touch the whole service and still commute,
   being reads. It needed two more models, both stated in the output: `Vec::len` reads the vector
   it is given, and a `format!` whose literal is on the line after `format!(`. Lean decides
   `c46_hindB` and gives `c46_sound`. Its red check: with `get_vote_accounts = write`, Lean
   refutes `c46_hindB`.

   lemmy's `check_notifications_allowed` (c48) took a few more models, each stated in the
   output: free functions whose first argument plays the receiver (`DbPool::read_block = read`),
   indexing an array as a reference to the whole array, `ok`, `flatten`, `unwrap_or` and `!=`
   as functions of their arguments, and a string constant the compiler promoted (`"mute"`). Its
   `#[psync::fresh]` hint, one pooled connection per statement, is erased with the other hints:
   the compiled code shares one `pool`, which no call writes under the specs, so the proof does
   not rest on the hint. The red check: with `read_block = write`, Lean refutes `c48_hindB`.

   **A loop** (l15, delta-rs's `check_files_available`, one HEAD per data file). A prefetched
   loop's premise is about every pair of different items, which no finite check of the whole
   loop can enumerate. `verify/LoopFootprint.lean` decides it on the body, compiled once: item
   `i`'s copy reads the item as element `i` of the collection and the locals bound in the body
   as its own (each item's prefix runs in a future of its own), and `loopHindB` compares two
   copies symbolically. `suite2lean.py` finds the compiled loop (`next`, the `Some(file)`
   binding), cuts its body into prefix and rest by the lines `psync-cert --index` records, and
   writes `verify/CharonLoops.lean`, where Lean decides `l15_loopHindB` and builds `l15_region`,
   the loop as a step of the lane, from it and `l15_ok`. Each item's early return writes its own
   exit slot. The red check: with `ObjectStore::head = write`, Lean refutes `l15_loopHindB`.
   DataFusion's `infer_schema` (l16) followed: its rest pushes each schema into a vector outside
   the loop, which only the rest touches, so the prefixes (one GET each) still run ahead. Lean
   decides `l16_loopHindB`; with `get = write`, it refutes it.

   mise's `commit` (l17) and iggy's `route_data` (l18) are loops psync splits (fission): the
   carried part (`published.insert(..)`, `table_to_message.remove(..)`) runs for every item first.
   Each item then writes a service at a key that is the item itself (`put_blob(upload)`,
   `write_data(table_name, ..)`). Different items have different keys: that is premise P3a again,
   now inside a path. `LoopFootprint.lean` models it with a key mark in the template body, which
   item `i`'s copy reads as its own key, so two items' keys never meet while the whole service
   still overlaps each (`loopHindK`). Lean decides `l17_loopHindB` and `l18_loopHindB`; with the
   targets dropped from the specs, it refutes both.

   zed's `fetch_extensions_from_blob_store` (l14) and neon's `tenant_scan_remote_handler`, a loop
   over shards with a loop over timelines inside (l13 and l12), followed. kube-rs's
   `Discovery::run` (l11) hoists a guard: psync runs the condition and the query ahead and leaves
   the map insert behind, on the same statement. The index records the guard's own lines, so the
   cut keeps the insert in the rest, where it belongs.

   The loops of `tests/graph.rs` call its timers `io` and `record`, which the macro declares
   `read`. The model takes that declaration as the spec, as psync does: `record` also pushes to
   the log it is given, and the proof holds relative to the declaration. Three more pieces of
   psync's rewriting show in the cut. `written += io(T, batch).await` runs the `io` call ahead and
   leaves the `+=`, on one line (l6), so the index gives the hoisted await's span with columns. An
   inverted guard, `if c { ..; continue }` followed by awaited work (l8), runs its condition and
   the work ahead, and the index gives those lines. And a call to the crate's own function in the
   body puts the callee's locals in a frame of each item's own, since a frame is fresh on every
   call. A split `while` loop (l7) has no item, but psync's first half collects each
   iteration's carried binding into a vector that the prefetched half runs over, so that binding
   is the item. Likewise, a loop in a loop that psync flattens into one loop over pairs (l9)
   runs the inner body once per pair, element n of psync's vector of pairs. l4 is refuted, and should be: its items read the cache that later items write, which is
   harmless only because writing the same value twice changes nothing. A footprint cannot see
   that; `#[psync::independent]` asserts it.
4. **Coroutines as such.** Erasure assumes what the macro guarantees: a statement's footprint does
   not depend on where it is suspended. To drop that assumption, an extractor has to handle
   `async fn` directly: Charon's support for coroutines, or `psync-driver`, which already reads the
   coroutines' MIR for `cargo psync check`, exporting bodies in the fragment. A statement
   `let a = f().await` is then the call of `f`'s coroutine body to completion. Its footprint is
   `f`'s summary, and the link check stays as it is.

What stays assumed on every step: that the extraction is faithful to the compiled code, the
models of functions without a body (`fs::write`, `Mutex::lock`, and the specs of library calls),
and the gaps of the fragment (references stored in memory, `unsafe`, unwinding). The specs are
the same claim the graph suite checks at run time (see [Checked against a
run](./effects.md#checked-against-a-run)): there each call's real footprint is compared with
psync's effect list, here the effect list's model is proved enough.

## What a certificate does not cover

- **That the places describe the statements.** This is the hypothesis `hind` of `check_sound`.
  For a fragment of MIR it is proved: `verify/Footprint.lean` (above). Of the 52 generated
  certificates, it is decided against compiled code for c31 and c35 under `files = "distinct"`
  (and c32's tokens-only certificate is refuted), under the models of body-less calls listed above. For the others it
  is not proved (see the table above). Their places come from
  the tokens and from the driver's facts about the compiled callees, including hidden state, so
  what they still omit is what the driver cannot see
  ([What the facts do not see](#what-the-facts-do-not-see)). The gap between real MIR and the
  fragment is what stays assumed.
- **Observed state.** Where a certificate hides observed places, its theorem is about everything
  else. That the hidden state is only measured, and never feeds a result, is the programmer's
  claim when they write `#[psync::observed]` or `observe(..)`.
- **Prefetched loops.** Certificates cover regions. A loop's prefix is checked by the macro's
  refusal rules, and certifying it is the next step.
- **Exit replay.** `replay_correct` in `Schedule.lean` proves the rule in general. Certificates do
  not yet record each statement's exits.
- **The generated Rust**, which rustc type- and borrow-checks.

## Prior work and novelty

| Work | What it does | How psync differs |
|---|---|---|
| Translation validation (Pnueli et al., TACAS 1998; Necula, PLDI 2000) | After each compilation, a validator checks that the output means the same as the input. | psync's certificates are translation validation for a concurrency rewrite. Note the difference: Pnueli and Necula validate the output *code*; psync validates an abstract certificate (reads, writes, levels), and its link to the Rust code is proved only for a MIR fragment. |
| CompCert (Leroy, 2009) | A compiler proved correct in Coq. Its I/O trace must be identical before and after. | psync lets I/O events reorder where a specification says they commute. That is weaker than identical traces, and it is why psync needs a model of the world. |
| Safe Futures for Java (OOPSLA 2005) | Proves every safe schedule equivalent to a serial one, by permutation, for memory. | psync's theorems have the same shape, with outside-world effects in the trace, and are checked per function by a Lean checker that is itself proved sound. |
| Bell, *A Proof Theory for Loop-Parallelizing Transformations* (Princeton, 2014) | Coq proofs for DOALL, DOACROSS and pipelining, for memory. | psync covers I/O, per function. |

## Exercises

Each answer is what `check` returns. To try them, add the lines to a file that imports `Cert`
and `open PsyncCert`, and run it with `lake env lean` in `verify/`:

```lean
#eval check { profilePage with levels := [[[0, 1], [2], [3]]] }
```

1. `[[[0, 1], [2], [3]]]`: `user` and `posts` as one chain, `avatar` and `friends` beside it.
2. `[[[0], [1, 2], [3]]]`: `avatar` chained after `posts` instead of `user`.
3. `[[[0], [1], [3]], [[2]]]`: `avatar` alone, in a second level.
4. `[[[0, 2, 1, 3]]]`: one chain, with `avatar` moved ahead of `posts`.
5. psync's edge reason is ``writes `self.groups` ``. Why is the place `p/self/groups`, and why
   does it conflict with a statement that reads `self`, but not with one that reads
   `self.mode`?

<details>
<summary>Answers</summary>

1. `false`. `avatar` reads `[10]`, which `user` writes, and the two are in different chains of
   one level.
2. `false`, for the same reason. Chaining it after `posts` does not order it after `user`.
3. `true`. It is slower than psync's schedule, but safe: `avatar` starts after the first level,
   including `user`, has ended.
4. `true`. A single chain runs in its own order, and the second question allows that order:
   `avatar` passes only `posts`, which it is independent of. `check` accepts every safe
   schedule, not only psync's.
5. A place is a path of names, and two places overlap when one is a prefix of the other.
   `p/self` is a prefix of `p/self/groups`: reading all of `self` reads `groups`. `p/self/mode`
   and `p/self/groups` first differ at the third segment, so they are apart.

</details>

The next five are about [the route](#the-route): a loop certificate decided on the compiled body.
Predict the answer, then check it against `verify/CharonGraph.lean` and `scripts/charon/README.md`.

6. ```rust,ignore
   #[psync::independent]
   for k in keys {
       if !cache.contains_key(&k) {
           let v = io(T, k * 2).await;
           cache.insert(k, v);
       }
   }
   ```
   Does Lean decide `loopHindK` for this loop's compiled body? If not, is the program wrong?
7. `written += io(T, batch).await;` is one line. psync runs `io` ahead and leaves the `+=`
   behind. What goes wrong if the cut into prefix and rest is made by source line, and what does
   the index give to avoid it?
8. With `CasClient::put_blob = write(target = 0)`, the loop `for upload in uploads {
   cas.put_blob(upload).await?; }` is proved. With `CasClient::put_blob = write`, it is refuted.
   Why?
9. Charon put the `StorageLive` of a temporary holding `item * 2` before the loop. Under what
   condition may the model still give each item its own copy of that temporary?
10. With `io = write` in the specs, every `tests/graph.rs` loop should be refuted. One, a loop
    nested in a loop, was still "proved". What does that say about its model?

<details>
<summary>Answers</summary>

6. No. The prefix reads `cache` (`contains_key`) and the rest writes it (`insert`), so item 2's
   prefix, run ahead, can miss item 1's insert. The program is still right: with a repeated key,
   both items compute and insert the same value. That idempotence is invisible to footprints, and
   `#[psync::independent]` is the programmer's word for it. The refutation is the correct
   verdict on the footprints.
7. The `+=` lands in the prefix, so every item's prefix writes `written`, and two items conflict.
   psync's code does not do that. `psync-cert --index` gives `prefix_cols`, the span of the
   hoisted `io(T, batch).await` with columns. A compiled statement on that line is in the prefix
   only if its span lies inside, so the call is prefix and the `+=` is rest.
8. A target makes the write's place the item's key: in the loop body, a mark that item `i`'s copy
   reads as its own key, so two items' writes never meet. Without a target, each call writes the
   whole service, and two items' writes overlap.
9. When nothing outside the loop names it, and every read of it in the body comes after a write in
   the same iteration. Then no value can pass from one iteration to the next, or out of the loop.
   If either fails, it stays shared, which can only make a proof fail.
10. The model did not contain the call: its prefix was empty. psync had flattened the two loops
    into one over pairs, and the cut of the outer loop's body found none of the prefix, which was
    inside the inner loop. A proof about an empty model is vacuous. The generator now refuses an
    empty prefix, and a prefix inside a nested loop. A red check, which must fail, is what found
    it. The loop is now modelled as psync runs it: the index says it was flattened, and the
    template is the inner body, once per pair.

</details>

## What you can now decide yourself

- What a certified schedule guarantees, and what it takes as given: the places, and any premise
  named in the theorem.
- Whether a certificate's verdict is about the build you run: psync-cert certifies the schedule
  `cargo build` compiles.
- Where a proof stops at assumed models (`fs::write`, `Mutex::lock`), and so what is left to
  check by other means.
- Whether a loop certificate proved against compiled code says what you think: what the specs
  declare, how the body was cut, which locals are each item's own, and whether a red check fails.

## Where to start reading

- George Necula, *Proof-carrying code*, POPL 1997: proofs shipped with code.
- Amir Pnueli, Michael Siegel and Eli Singerman, *Translation validation*, TACAS 1998: translation validation.
- George Necula, *Translation validation for an optimizing compiler*, PLDI 2000: validation for an optimizing compiler.
- Antoni Mazurkiewicz, *Trace theory*, Advances in Petri Nets, LNCS 255, 1987: the equivalence the checker proves.

Backward from Necula (2000) to Pnueli et al.; forward, citations that mention *certificate* and *scheduling*. [The literature, mapped](../literature.md#translation-validation) places this line among the others.
