# A tour of the repository

This part is for people who want to change psync. It assumes the
[Foundations](../foundations/index.md) part, or the same background. It shows where everything
lives, how a change travels through the code, how to set up a development environment, and how
to check a change before you send it.

## Definitions

- The **workspace** is the Cargo workspace at the root: every crate built with stable Rust.
  `psync-check` is outside it.
- The **pinned nightly** is the Rust toolchain `psync-check/rust-toolchain.toml` names
  (`nightly-2026-11-20`, with `rustc-dev`). The driver links rustc's internal crates, which change
  between nightlies.
- The **generated code** is what `#[psync::graph]` writes in place of a function. The **runtime**
  (`psync::__private`) is what that code calls.
- A **fixture** is a small crate that a test checks psync against, such as
  `psync-check/tests/fixtures/hidden`.

## The crates

| Path | What it is | Built with |
|---|---|---|
| `psync-macros/` | the proc-macro crate: `#[graph]` and the hint attributes, all thin wrappers | stable |
| `psync-graph/` | the analysis and code generation behind `#[graph]`, as an ordinary library; the `psync-expand` tool; the Foundations examples | stable |
| `src/` (crate `psync`) | what users depend on: re-exports the macros, the runtime the generated code calls (`graph_rt.rs`, as `psync::__private`), and the executors | stable, `no_std` |
| `psync-play/` | the playground on this site: `psync-graph` compiled to WebAssembly, so the book's examples run in the browser | stable, plus the `wasm32-unknown-unknown` target |
| `psync-check/` | `cargo psync` and `psync-driver`, the compiler-level checks and facts | the pinned nightly |
| `verify/` | the Lean proofs and the Lean tutorial (`PsyncVerify`), and the certificates `psync-cert` generates (`GeneratedCerts`) | Lean 4.22 |
| `tests/` | behaviour tests of the macro and the executors | stable |
| `examples/graph_suite/` | sixteen real-world shapes, each run sequentially and with psync | stable |
| `book/` | this book (mdBook) | `mdbook` |
| `learning/` | one dated entry per solved problem: what happened, what would have been better, and the change that followed | none (Markdown) |
| `docs/` | research notes (`docs/research/`) and the slide decks (`docs/slides/`) | none (Markdown, PDF) |
| `scripts/` | the site build (`build-site.sh`) and the GitHub source URL it gives doc-gen4 when the checkout has no GitHub remote (`docgen-origin.sh`), its link preflight (`check-api-links.sh`) and the deploy that runs both (`deploy-book.sh`); offline tests for the source URL, the preflight and the deploy (`test-docgen-origin.sh`, `test-check-api-links.sh`, `test-deploy-book.sh`) | `bash` |

`psync-check` is outside the Cargo workspace (`exclude` in the root `Cargo.toml`), because it
links rustc's internal crates and needs its own toolchain.

## The life of an annotated function

Follow one `#[psync::graph] async fn` through the code, in the order things happen.

1. **`psync-macros/src/lib.rs`** `graph(attr, item)` converts the token streams and calls
   `psync_graph::expand`.
2. **`psync-graph/src/lib.rs`** `expand` parses the options (`Options::parse`, in `options.rs`), honours `off` and
   `PSYNC_GRAPH=off`, and calls `transform_fn`. That builds the `Scope` (which bindings are `mut`,
   `&mut` handles or `#[psync::fresh]`), loads the compiler facts if `PSYNC_FACTS` is set
   (`facts.rs`), runs the `Rewriter`, strips the hints, and adds the `__PSYNC_GRAPH` marker.
3. **`rewrite.rs`** `Rewriter` is a `VisitMut`. For each block of async code, innermost first, it
   sends `for` and `while` loops to `loops/`, then calls the hoisting and scheduling steps.
4. **`hoist.rs`** splits statements so each hidden await becomes its own binding.
5. **`classify.rs`** decides for each statement: node or barrier, and for a node, what it binds,
   whether it awaits, may exit or may panic, and its effects (from `effects/`) and accesses (from
   `access.rs`).
6. **`schedule.rs`** `plan` draws the edges (`depends`), fuses chains and assigns levels. `emit`
   generates each level's join, with `exits.rs` providing the code that records exits and replays
   them.
7. **`src/graph_rt.rs`** is what the generated code calls at run time: `maybe_done_at` (a chain),
   `over_at` and `join_all_bounded` (a prefetched loop), `Branch` and `Rethrow` (the `?`
   plumbing), and the markers `job_at` and `gated_by`. In a synchronous function, `par_run`
   (`src/par.rs`, with the `std` feature) runs a level's chains on psync's thread pool.

`#[graph(explain)]` prints the report that steps 5 and 6 build (`Report` in `report.rs`), and
`psync-expand` prints it as JSON with the generated code.

### Walk it yourself

Save the function below as `refresh.rs` anywhere. `psync-expand` only parses the file, so it doesn't need
to compile. Then run `cargo run -p psync-graph --features cli --bin psync-expand -- refresh.rs 2`
from the repository root, giving the full path to `refresh.rs`.

```rust,ignore
#[psync::graph(explain)]
async fn refresh(api: &Api, cache: &mut Cache, id: u64) -> Result<(), Error> {
    let user = api.get_user(id).await?;
    let posts = api.get_posts(id).await?;
    cache.store(user, posts);
    Ok(())
}
```

The `explain` field of the JSON is the report. CI checks this copy with `scripts/check-book-examples.py`:

```text
region 0:
  n0: user = get_user()? [await] {read `api` `id` (get_user)}
  n1: posts = get_posts()? [await] {read `api` `id` (get_posts)}
  n2: cache . store (user , po
  n0 -> n2 (reads `user`)
  n1 -> n2 (reads `posts`)
  level 0: n0 || n1
  level 1: n2
  relies on P11a for `api`: no other client may depend on the order of these calls (`snapshot(..)` checks it, `consistency = strict` keeps it)
```

Trace each part of the output back to the code that produced it:

| Output | Produced by |
|---|---|
| `n0`, `n1`, `n2`: one node per statement, with `[await]` and `?` | [`classify.rs`](https://github.com/sahastasai/psync/blob/main/psync-graph/src/classify.rs) (step 5) |
| `` {read `api` `id` (get_user)} ``: the effect, and the verb it came from | `READ_VERBS` in [`effects/names.rs`](https://github.com/sahastasai/psync/blob/main/psync-graph/src/effects/names.rs) |
| `` n0 -> n2 (reads `user`) ``: an edge and its reason | `depends` in [`schedule.rs`](https://github.com/sahastasai/psync/blob/main/psync-graph/src/schedule.rs) (step 6) |
| `level 0: n0 \|\| n1`: the statements that run together | `plan` in [`schedule.rs`](https://github.com/sahastasai/psync/blob/main/psync-graph/src/schedule.rs) |
| `relies on P11a`: the premise the schedule assumes | [`report.rs`](https://github.com/sahastasai/psync/blob/main/psync-graph/src/report.rs) |
| `expanded`: `maybe_done_at`, `Branch::branch`, `Rethrow::rethrow` | `emit`, and [`exits.rs`](https://github.com/sahastasai/psync/blob/main/psync-graph/src/exits.rs), calling into [`src/graph_rt.rs`](https://github.com/sahastasai/psync/blob/main/src/graph_rt.rs) (step 7) |

### Scan files without annotating them

`psync-expand` shows one function. `psync-scan` asks a wider question: if every function in these
files carried `#[psync::graph]` with default options, which ones would overlap two waits? It is
how [the audit](../phase2/audit.md) measured real crates, and it is the quickest way to see
whether a change to the analysis finds more, or less, in code you did not write. It parses the
files and changes nothing, so, like `psync-expand`, it needs neither the files' crates nor their
dependencies.

Save this file as `scan.rs` and run, from the directory that holds it,
`cargo run -q --manifest-path PSYNC/Cargo.toml -p psync-graph --features cli --bin psync-scan -- scan.rs`,
where `PSYNC` is your psync checkout. The four functions are four cases: a synchronous function
that blocks on two requests, one that runs two processes, the async `refresh` from above, and a
`const fn`.

```rust,ignore
use std::process::Command;

fn profile(id: u64) -> Result<(String, String), ureq::Error> {
    let user = ureq::get(&format!("{API}/users/{id}")).call()?.into_string()?;
    let posts = ureq::get(&format!("{API}/posts/{id}")).call()?.into_string()?;
    Ok((user, posts))
}

fn sizes(a: &str, b: &str) -> std::io::Result<(Vec<u8>, Vec<u8>)> {
    let x = Command::new("du").arg(a).output()?;
    let y = Command::new("du").arg(b).output()?;
    Ok((x.stdout, y.stdout))
}

async fn refresh(api: &Api, cache: &mut Cache, id: u64) -> Result<(), Error> {
    let user = api.get_user(id).await?;
    let posts = api.get_posts(id).await?;
    cache.store(user, posts);
    Ok(())
}

const fn twice(x: u32) -> u32 {
    x * 2
}
```

Standard output gets one tab-separated line per region found, and standard error the summary
line. CI checks this copy with `scripts/check-book-examples.py`:

```text
scan.rs	3	profile	blocking	2	1	user = ureq :: get (& format !…? | posts = ureq :: get (& format !…?
scan.rs	15	refresh	async	3	1	user = get_user()? | posts = get_posts()?
psync-scan: 1 files, 3 functions, 2 with a concurrent region (2 regions)
```

Read it against the file:

- **`profile`** is `blocking`: in synchronous code, a `ureq` call that waits (`.call()`) plays the
  part of an await (`blocks_on_world` in
  [`classify.rs`](https://github.com/sahastasai/psync/blob/main/psync-graph/src/classify.rs)).
  Its region has 2 statements, and 1 level holds two waiting chains.
- **`refresh`** is `async`, with the same region as in the walk above.
- **`sizes`** is missing although both statements block: every process writes the `process`
  domain, so the second `du` is ordered after the first, even for two different programs. To see
  the edge, run the same command with `--bin psync-expand -- scan.rs 9`. The scan reports only regions where two waits share a level.
- **`twice`** is not counted: the summary says 3 functions, because `const fn`s are skipped.

`--sync` or `--async`, given first, keeps only one kind of function, so `--sync scan.rs` prints
only the `profile` line. The tool has no `--help`: any other argument is taken as a file, and a
file that cannot be read or parsed is skipped silently, so check that the summary's file count is
what you gave it. A `PANIC` in the fourth column is a psync bug. All the columns are in
[the tools reference](../reference/tools.md#psync-scan).

## The life of `cargo psync build`

1. **`psync-check/src/bin/cargo-psync.rs`** runs `cargo check` in `target/psync`, with
   `RUSTC_WRAPPER` set to `psync-driver` and the environment variables in `psync_check::env`.
2. **`psync-check/src/bin/psync-driver.rs`** is rustc with a callback. After analysis it runs the `Checker`
   and the `Analyzer`, from `psync-check/src/driver/` (`checker.rs` and `analysis.rs`).
3. **`analysis.rs`**: `Analyzer::summarize` computes summaries from MIR. Each body's own effects
   come from `local` and `call`, and summaries are fixed points over call-graph components
   (`component`). `call_facts` writes a fact for every call site in annotated functions, and
   `write_summaries` writes the crate's summary file. What a call does by its resolved path
   (`io_effect`) is in `calls.rs`, and hidden state (`Held`, `Statics`) in `state.rs`. In
   `checker.rs`, `Checker::run` finds the macro's markers (`markers`) and checks each level and
   loop prefix.
4. **`src/lib.rs`** (`psync_check`, no compiler dependency) holds the shared model: `Effect`,
   `conflict`, the summary and findings file formats, and `link`, which resolves deferred `dyn`
   calls over the whole build. `facts_text` writes `facts.tsv`.
5. Back in **`cargo-psync.rs`**, `check_and_link` re-runs the check when linking resolved new
   calls. `build` then runs one more check pass with `PSYNC_FACTS` pointing at `facts.tsv`. In it,
   the macro (step 2 above) schedules with the facts, and the driver checks the schedule that
   results. Last, it runs a plain `cargo build` (no driver, the normal target directory) with the
   same `PSYNC_FACTS`, so the binary gets the schedule that was just checked.

## Setting up

```sh
git clone <the repository> && cd psync
cargo test --no-default-features        # the macro and the single-core executor
```

The default feature `rp235x` builds the embedded executor for the RP2350. On a host,
`--no-default-features` (and `--features std` for `MultiExecutor`) is what you want.

For `psync-check` you need rustup, which reads `psync-check/rust-toolchain.toml` and installs the
pinned nightly with `rustc-dev` on first use:

```sh
cd psync-check
cargo test                    # builds the driver and runs it on the fixture
cargo install --path . --locked   # puts cargo-psync and psync-driver on your PATH
```

rust-analyzer needs `rustc_private` support to understand the driver. `psync-check/Cargo.toml`
sets `[package.metadata.rust-analyzer] rustc_private = true`. Open `psync-check/` as its own
project so the pinned toolchain is used.

Lean: install `elan`, which reads `verify/lean-toolchain` (Lean 4.22.0). `cd verify && lake build
PsyncVerify GeneratedCerts` fetches nothing, because the proofs use only Lean's core library.

### Previewing the book and building the complete site

A **book preview** renders the chapters. A **complete site** also includes the WebAssembly
playground, Rustdoc and Lean declaration pages. Choose the smallest build that checks your
change, and distinguish a readable chapter from a complete API reference.

From the repository root, preview a prose edit with:

```sh
(cd book && mdbook build)
```

Then open `book/book/index.html` relative to the repository root. If mdBook is not on your
PATH, use `(cd book && nix-shell -p mdbook --run 'mdbook build')` instead.
A fresh book-only build does not generate `book/book/api/` or the playground Wasm binary;
following those links or running the playground needs the complete build. Existing generated
files are not evidence that they match your current source.

For a change involving generated API references or the playground, run from the repository root:

```sh
scripts/build-site.sh
scripts/check-api-links.sh
```

The build needs Cargo with the `wasm32-unknown-unknown` target and a working Wasm linker,
the driver's pinned nightly with `rustc-dev`, and Lean 4.22.0. Its first doc-gen4 build
fetches and compiles dependencies. The script uses mdBook from PATH or its Nix fallback,
builds the playground, and copies Rustdoc and Lean output into `book/book/`.
The read-only preflight checks that API links resolve in that output; a successful chapter
build alone does not establish that property. These commands build and check local files.
Publishing is a separate action subject to the project's current release authorization.

Links between chapter pages are relative, so those pages work offline and under any base path;
`scripts/check-book-links.py` checks the rendered HTML, including fragment IDs, and
fails on any link that does not resolve or a build with no book pages. Build first:
an empty directory is not evidence that links resolve. CI also runs the offline
Rust controls in `scripts/test-book-links.rs`: valid relative links must pass,
while planted missing files, wrong anchors and escaping paths must fail. The
controls check API links both before and after the API reference is built.
One more control plants a wrong expectation and asserts that the failure
message names both the expected diagnostic and the checker's actual output.
Run them as CI does: `rustc --edition=2021 --test scripts/test-book-links.rs`.

## Before you send a change

Run all of these. Each takes from seconds to a couple of minutes.

```sh
cargo test --no-default-features                                    # graph + scheduling tests
cargo test --no-default-features --features std --test multi        # MultiExecutor
cargo test -p psync-graph --features cli                            # analysis unit tests, Foundations examples
cargo run --example graph_suite --no-default-features -- --brief    # speedups: geometric mean ~2.7x
(cd psync-check && nix-shell -p rustup --run 'cargo test')                                    # driver: check, --facts, fix
(cd verify && lake build PsyncVerify GeneratedCerts)                # proofs and certificates
(cd book && mdbook build)                                           # the book
./scripts/check-book-links.py                                       # every link in it resolves
./scripts/check-book-examples.py                                    # every report in it is psync's
./scripts/check-book-files.py                                       # every source file is named in it
./scripts/check-learning-headings.sh                                # every learning entry has its three headings
```

A fixed bug gets a dated entry in `learning/`, in the same change as the fix. The gate
checks that each `learning/2026-*.md` file has a heading for each of the three parts: what
happened, what would have been better, and the change that followed. It exits 1 and names
the file and the missing part when one is absent.

If your change alters what psync does, it changes the book too. Update the chapter that
describes the behaviour, and the report output it shows. A new source file needs a row in a
file table ([the analysis](../internals/overview.md#the-modules), [the runtime](../internals/runtime.md#the-crates-files),
or `psync-check/README.md`). The rest of this part gives the
recipes for the most common changes:

- [Adding an effect rule](./effect-rule.md): teach the macro or the driver what a call does.
- [Adding a check](./check.md): a new warning in `cargo psync check`.
- [Adding a test](./tests.md): which suite, and how.

## Writing for the book

- **Reports** you show after a Rust example (a `text` block starting with `region`, or with the
  `psync::graph` header) are checked against what psync prints, by
  `scripts/check-book-examples.py`. Paste real output.
- **Quizzes** are plain fenced blocks, turned into widgets by `book/theme/quiz.js`. No
  preprocessor is needed, and the block reads well as text:

  ````text
  ```quiz
  ? The question. `code` works.
  + A right answer (several `+` make it "pick all that apply").
  - A wrong answer.
  > Why, shown after the reader answers.
  ```
  ````

- **Benchmark figures** are SVG drawn by `scripts/figures.py` into `book/src/figures/` and
  included with `\{{#include ../figures/NAME.svg}}`. The numbers live in the script, next to the
  name of the chapter that measured them: change both together, then run the script.

## Exercises

For each situation, name the file you would open first, and the command that shows your fix
works. Answer from the two "life of" lists above.

1. A user reports that psync treats `client.head(url).await` as a write, so it never overlaps
   with anything.
2. `psync-expand` prints the schedule you expect, but `cargo psync check` warns about the same
   function.
3. In a chain where two statements both fail, the caller sees the second statement's error
   instead of the first's.
4. You changed how one kind of effect is described in reports. CI fails, but no Rust test fails.
5. `cargo psync build` checked a schedule, yet the binary behaves as if it was built without the
   compiler's facts.

<details>
<summary>Answers</summary>

1. `psync-graph/src/effects/names.rs`: the verb tables (`READ_VERBS` already lists `head`, so look at
   how the call was classified: `#[psync::graph(explain)]` or `psync-expand` shows the effect and
   where it came from). Check with `cargo test -p psync-graph --features cli --lib`, adding a unit
   test for the call.
2. The driver: `psync-check/src/driver/checker.rs`, `Checker::run`, which compares the macro's
   markers with what MIR says. It builds with the pinned nightly, so check with
   `(cd psync-check && nix-shell -p rustup --run 'cargo test')`.
3. `psync-graph/src/exits.rs`, which records exits and replays them in program order, and the `?`
   plumbing in `src/graph_rt.rs` (`Branch`, `Rethrow`). The test that states the rule is
   `errors_are_replayed_in_program_order` in `tests/sync.rs`, and
   `cargo test --no-default-features` runs it.
4. The book. Reports shown in it are compared with what psync prints, so the chapter that shows
   that effect needs the new output. Run `./scripts/check-book-examples.py` to see which.
5. Step 5 of the life of `cargo psync build`, in `psync-check/src/bin/cargo-psync.rs`: the last
   plain `cargo build` must see the same `PSYNC_FACTS` as the check pass. Otherwise the macro
   schedules without facts, and the binary gets a schedule nobody checked.

</details>

## What you can now decide yourself

- Which crate a change belongs in, and which toolchain builds it.
- Where in the life of a function, or of `cargo psync build`, a behaviour comes from, and so
  which file to read first.
- Whether a change is ready to send: every command above passes, and the chapter that describes
  the behaviour says what it now does.

## Where to start reading

- Benjamin Livshits et al., *In defense of soundiness: a manifesto*, Communications of the ACM, 2015: be exact about what a tool guarantees.
- Al Bessey et al., *A few billion lines of code later: using static analysis to find bugs in the real world*, Communications of the ACM, 2010: what makes a checker usable.

Before adding a feature, find its line in [The literature, mapped](../literature.md) and read one paper from it.
