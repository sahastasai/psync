# Environment variables and tools

## Definitions

- An **environment variable** here is read by the macro when it expands, or by `cargo psync`
  and its driver. Cargo does not track the macro's, so a build must be redone by hand when one
  changes.
- A **tool** is one of psync's command-line programs: `cargo psync`, and `psync-graph`'s
  `psync-expand`, `psync-scan`, `psync-predict` and `psync-cert`.

## `PSYNC_GRAPH`

| Value | Effect |
|---|---|
| `off` | every `#[psync::graph]` function in the build compiles as written |
| unset or anything else | normal rewriting |

The variable is read when the macro expands. Cargo does not track it, so touch the annotated
files, or use a separate `CARGO_TARGET_DIR`, whenever you change it. See
[Comparing builds](../guide/comparing.md).

## `PSYNC_GUESS`

| Value | Effect |
|---|---|
| `none`, `verbs`, `all` | the `guess` level of every `#[psync::graph]` function in the build ([Attributes](./attributes.md)), unless the function's own option sets it |
| unset | each function's own option, or the default, `verbs` |

For experiments that compare the levels over a whole crate. Cargo does not track it either:
build each level in its own target directory.

## `cargo psync`

```sh
cargo psync check [--deny] [--notes] [--facts] [CARGO CHECK ARGS...]
cargo psync build [--deny] [--notes] [CARGO BUILD ARGS...]
cargo psync fix [CARGO CHECK ARGS...]
cargo psync summaries [CRATE] [--all]
cargo psync pdg [FUNCTION] [--entries] [--from HANDLER]
```

`pdg` prints the dependence graphs the last `check` built; `--entries` lists the entry points
(`main`, axum and actix-web handlers with their routes) and `--from HANDLER` the graphs of what
one request runs ([Entry points](../internals/compiler.md#entry-points-where-a-request-starts)).

Checks `#[psync::graph]` rewrites against the compiled bodies of callees. Built from `psync-check/`
with a pinned nightly (`cd psync-check && cargo install --path .`). See
[Checking rewrites](../safety/check.md).

| Variable | Set by `cargo psync` | Meaning |
|---|---|---|
| `PSYNC_SUMMARY_DIR` | `target/psync/summaries` | where the driver writes and reads per-crate effect summaries |
| `PSYNC_FINDINGS_DIR` | `target/psync/findings` | where the driver writes per-crate findings (JSON) |
| `PSYNC_CHECK_DENY` | `--deny` | `1`: findings are errors |
| `PSYNC_CHECK_NOTES` | `--notes` | `1`: also report output order and interior mutability |
| `PSYNC_LINKED` | `target/psync/linked.json` | the driver reads the link step's resolution of `dyn` calls |
| `PSYNC_LINKED_STAMP` | hash of `linked.json` | tracked by the driver, so workspace crates are re-checked when it changes |
| `PSYNC_FACTS` | `target/psync/facts.tsv` (`build`, `check --facts`) | the macro schedules with these facts ([Scheduling with compiler facts](../safety/facts.md)) |
| `PSYNC_FACTS_STAMP` | hash of `facts.tsv` | read through `option_env!` in generated code, so cargo rebuilds when facts change |

## `psync-expand`

```sh
cargo run -p psync-graph --features cli --bin psync-expand -- FILE LINE [BOUND]
```

Applies `#[psync::graph]` to the innermost function containing `LINE` of `FILE` and prints JSON:
`function`, `start_line`, `end_line`, `bound`, `changed`, `explain`, `report` and `expanded`. The
`cli` feature enables span locations, so line numbers appear in reports. See
[Reading the report](../guide/explain.md), and [the report's fields](#the-json-report) below.

## `psync-scan`

```sh
cargo build --release -p psync-graph --features cli --bin psync-scan
target/release/psync-scan [--sync | --async] FILE...
```

Applies `#[psync::graph]` with default options to every function of every file, as if each were
annotated, without changing the files. It prints one tab-separated line per region where two
waiting statements (awaits, or blocking calls) share a level in different chains:

| Column | Meaning |
|---|---|
| 1 | file |
| 2 | the function's first line |
| 3 | the function's name |
| 4 | `blocking` (synchronous code, [Phase II](../phase2/using.md)) or `async` |
| 5 | the region's number of statements |
| 6 | the number of levels in which two or more chains wait |
| 7 | the first four waiting statements, separated by ` \| ` |

A summary line (files, functions, functions with a concurrent region, regions) goes to stderr.
`--sync` scans only synchronous functions, `--async` only `async` ones; `const fn`s are skipped.
A panic in the analysis prints `PANIC` in column 4 and the scan continues: report it, it is a
psync bug. The scan measures what psync finds *without hints*, so helpers that hide a request
are not seen. See [The audit](../phase2/audit.md), and, for a worked run on a small file,
[the contributor's tour](../contributing/index.md#scan-files-without-annotating-them).

## `psync-cert`

```sh
cargo run -q -p psync-graph --features cli --bin psync-cert -- --validated RECORD \
    [--facts FACTS]... [--expect-unsafe PREFIX]... [--index FILE] [--table FILE] FILE... > verify/Certs.lean
```

`RECORD` is the `validated.tsv` that `cargo psync check` writes: a region it has no record of gets
no certificate (see [Certificates](../safety/certificates.md#running-it)). The other options:

| Option | Meaning |
|---|---|
| `--facts FACTS` | what the compiler found the calls really touch (`verify/facts.tsv`, from `scripts/cert-facts.sh`): callees' file and service effects, hidden state, panics |
| `--expect-unsafe PREFIX` | a schedule in a file under `PREFIX` that is unsafe gets a theorem `check cN = false` instead of failing the run (the driver fixture plants such schedules on purpose) |
| `--table FILE` | one tab-separated row per rewritten region and prefetched loop: certified, or why not (`verify/certified.tsv`) |
| `--index FILE` | JSON: where each certificate's statements are in the source, for tools that find them in compiled code (`scripts/charon/suite2lean.py`) |

An `--index` entry for a region is `{id, file, function, region, lines}`, with `lines` one
`[first, last]` per statement. For a prefetched loop it is `{id, file, function, loop, prefix,
prefix_cols, fission, flattened}`:

- `loop` is the loop's first and last line.
- `prefix` lists the lines run ahead for each item. A guard psync hoists out of an `if` gives only
  its condition's and awaited statements' lines, not the whole `if`, whose rest stays in the body.
- `prefix_cols` lists, for each await hoisted out of a statement's operands, the awaited
  expression's `[line, column, end line, end column]` (0-based columns). In
  `x += f().await`, `f()` runs ahead and the `+=` stays.
- `fission` says whether the loop was split.
- `flattened` says whether it was a loop directly inside a loop, rewritten as one loop over the
  pairs.

Writes a Lean module with a certificate for every concurrent region of every `#[psync::graph]`
function in the files (and every `example!` of `graph_suite`), each with a theorem
`check cert = true` proved by `decide`. `scripts/certify.sh` regenerates the repository's own
certificates and checks them with Lean; CI fails if `verify/Certs.lean` is out of date. See
[Certified schedules](../safety/certificates.md).

## `psync-predict`

```sh
cargo run -p psync-graph --features cli --bin psync-predict -- FILE LINE TRACE [BOUND]
```

Predicts the time of one measured run under psync's schedule. `TRACE` has one `LINE COST` pair per
line, for each call of the function as written. Prints the measured and predicted time, and the
chain that sets each level. A trace of several runs separated by `---` lines is grouped by path
(the lines each run ran): each path gets its share of the runs, its mean measured and predicted
time, and the critical path of its slowest run. See [Predicting the
speedup](../guide/predicting.md).

## `graph_suite`

```sh
cargo run --example graph_suite --no-default-features [-- --brief] [-- FILTER]
```

Times 16 real-world functions before and after the rewrite, and checks that the results match. A
third, profiled run of each predicts the rewrite's time ([Predicting the speedup](../guide/predicting.md)). See
[Sixteen real-world shapes](../case-studies/graph-suite.md).

## Scripts

| Script | What it does |
|---|---|
| `scripts/certify.sh` | regenerate `verify/Certs.lean` with `psync-cert`, then `lake build` it |
| `scripts/check-book-examples.py` | run `psync-expand` on every book example that is followed by a report, and fail with a diff if psync now prints something else |
| `scripts/check-book-outputs.py` | run each example in its `OUTPUTS` table and fail if a chapter quotes a line of its output, in order, that it no longer prints |
| `scripts/spec-check/check_logs.py` | check Kubernetes audit logs (`--kube`) or S3 server logs (`--s3`) against the commutativity specifications ([What psync guarantees](../safety/world.md)) |
| `scripts/spec-check/selftest.sh` | the log checker on logs with planted violations |
| `scripts/charon/` | Rust → Charon → the MIR fragment of `verify/Footprint.lean` (its `README.md`) |
| `scripts/audit/` | the Phase II audit's harnesses for rustic and tauri ([The audit](../phase2/audit.md)) |
| `scripts/build-site.sh` | this book, every crate's Rustdoc under `/api/` and the Lean docs under `/api/lean/` |
| `scripts/check-docbuild-pins.sh` | that `verify/docbuild` pins UnicodeBasic to the pure-Lean revision its lakefile names, in both the lakefile and the manifest; `build-site.sh` runs it first |
| `scripts/deploy-book.sh` | `build-site.sh`, then the `/api/` link preflight, then `wrangler deploy --dry-run`; `--deploy` publishes, `--skip-build` reuses `book/book` |
| `scripts/check-api-links.sh` | the `/api/` link preflight: every `/api/` href in the book and every relative link inside the API pages names a file inside the built root; a `..` or a symlink that leaves the root counts as unresolved even when the file exists, since it is not part of the deployed site |
| `scripts/test-rp2350.sh` | host tests and the RP2350 firmware build (`--flash` to flash a board) |

## The JSON report

`psync-expand` prints one object. Its `report` is the `Report` struct of `psync-graph`
(`psync-graph/src/report.rs`), serialized field by field; indices are 0-based, lines 1-based, and a
line is 0 when the tokens carry no location (only the `cli` feature turns locations on).

| Field | Type | Meaning |
|---|---|---|
| `function`, `start_line`, `end_line` | string, number | the function chosen and its lines |
| `bound` | number | the loop prefetch bound used |
| `changed` | bool | some region runs two chains together, or some loop is prefetched |
| `explain` | string | the text `#[psync::graph(explain)]` prints |
| `expanded` | string | the generated function, pretty-printed |
| `report.regions[]` | object | one per analyzed region (two or more waits), below |
| `report.loops[]` | object | one per `for` loop considered for prefetching, below |
| `report.barriers[]` | string | waiting statements kept in place, each with the reason |
| `report.unclassified_writes` | bool | unclassified calls were taken as writes (`strict`, or `calls = write..`) |

A region:

| Field | Type | Meaning |
|---|---|---|
| `nodes[]` | object | its statements, in program order, below |
| `edges[]` | `[from, to, reason]` | `to` waits for `from`; `reason` is the text of the explain line (for example, reads `user`) |
| `chains[]` | array of node indices | statements fused into one chain, in program order |
| `levels[]` | array of chain indices | the chains that run together, level by level |
| `changed` | bool | some level has two or more chains |
| `unclassified[]` | `[line, call]` | awaited calls whose effect psync could not tell from the name |
| `cert[]` | `{reads, writes}` | per node, the places it may read and write, each a list of path segments: the certificate `psync-cert` turns into Lean |
| `runtime_checks` | number | chain pairs that run together because their computed file paths differ, and are ordered at run time if they turn out to overlap |

A node:

| Field | Type | Meaning |
|---|---|---|
| `label` | string | the statement's source, shortened |
| `line`, `end_line` | number | its first and last line |
| `awaits` | bool | it contains an `.await` |
| `blocks` | bool | synchronous code that blocks (Phase II), run on another thread |
| `effect` | bool | an ordinary statement with an effect: effects keep their order with each other |
| `effects[]` | string | its effects on files, the network, services, processes and the environment, as `explain` describes them |
| `exits` | bool | it may leave the function (`?`, `return`, `break`, a panic with facts) |
| `speculate` | bool | its writes may run ahead of earlier exits (`#[psync::speculate]`) |

A loop:

| Field | Type | Meaning |
|---|---|---|
| `label` | string | the loop header |
| `line`, `end_line` | number | its first and last line |
| `prefetched[]`, `prefetched_lines[]` | strings, `[first, last]` | the statements run ahead for each item, and their lines |
| `prefetched_cols[]` | `[line, column, end line, end column]` | of those, the awaits hoisted out of a statement's operands, with columns; omitted when there are none |
| `flattened` | bool | a loop directly inside a loop, run as one loop over the pairs; omitted when false |
| `bound` | number | how many items may be in flight |
| `changed` | bool | it was prefetched |
| `reason` | string | why it was left alone (empty when prefetched) |
| `check` | string | for items that name their own files: `checked at run time`, or why they could not be and distinct items are assumed |

`cargo psync check` writes one more JSON file per crate, `target/psync/findings/<crate>.json`
(`CrateFindings` in `psync-check/src/lib.rs`): `crate_name`; `checked_levels` and
`checked_loops`, the counts it checked; `functions`, a map from each rewritten function to
`[concurrent levels, prefetched loops]`; and `findings[]`, each with `severity` (`Warning` or
`Note`), `kind` (`conflict`, `speculative-write`, `loop-speculative-write`,
`loop-prefix-conflict`, `interior-mutability`, `output-order` or `cancellation`), `message`, `location`
(`file:line:column`), `function`, and `fix`, either `null` or the `#[psync::seq]` insertion
`cargo psync fix` applies (`{file, offset, insert}`). The summaries' format is in
[From MIR to summaries](../internals/compiler.md).

## Tests

```sh
cargo test --no-default-features --test graph        # macro behaviour
cargo test --no-default-features --test scheduling   # executor
cargo test -p psync-graph --features cli             # analysis unit tests
./scripts/test-rp2350.sh [--flash]                   # host tests and RP2350 firmware build
```

## Cargo features

| Crate | Feature | Effect |
|---|---|---|
| `psync` | `rp235x` (default) | RP2350 heap (`init_heap`), `WFE`/`SEV` parking and HAL dependencies, on `thumbv8m.main-none-eabihf` only |
| `psync-graph` | `cli` | the `psync-expand`, `psync-scan`, `psync-cert` and `psync-predict` binaries, line numbers, JSON reports |

## What you can now decide yourself

- Which tool answers your question: what psync would do (`psync-expand`, `psync-scan`), what it
would gain (`psync-predict`), whether it is right (`cargo psync check`), or what it proves
(`psync-cert`).
- When a build must be redone by hand: after changing `PSYNC_GRAPH` or `PSYNC_GUESS`.

## Where to start reading

- Todd Mytkowicz, Amer Diwan, Matthias Hauswirth and Peter Sweeney, *Producing wrong data without doing anything obviously wrong!*, ASPLOS 2009: comparing builds without fooling yourself.
- George Necula, *Translation validation for an optimizing compiler*, PLDI 2000: checking what a tool produced.

This is a reference page; each tool's chapter has its own reading.
