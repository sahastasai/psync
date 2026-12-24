# Adding a test

psync has a test suite for each kind of claim it makes. Pick the suite by the question your
test answers.

## Definitions

- A **suite** is one set of tests run by one command, answering one kind of question.
- A **tick** is one poll of psync's `Executor`. Behaviour tests count time in ticks, so they
  give the same numbers on every machine.
- A **mutant** is a deliberately broken copy of the code. A test **bites** when the mutant fails
  it; a test that passes on the mutant proves nothing about the code.

## The suites

| Question | Suite | Run |
|---|---|---|
| Does the analysis draw this edge, place this barrier, refuse this loop? | unit tests in `psync-graph/src/*.rs` | `cargo test -p psync-graph --features cli` |
| Does the rewritten function return the same thing, and overlap what it should? | `tests/graph.rs` | `cargo test --no-default-features --test graph` |
| Do the executors schedule as documented? | `tests/scheduling.rs`, `tests/multi.rs` | `cargo test --no-default-features`; `--features std --test multi` |
| Does the driver find this effect, report this finding, compute these facts? | the fixture, `psync-check/tests/fixture.rs` | `cd psync-check && nix-shell -p rustup --run 'cargo test'` (pinned nightly; system cargo fails) |
| Does a synchronous function keep its results, errors and panics on threads? | `tests/sync.rs` | `cargo test --no-default-features --features std --test sync` |
| Is this real-world shape faster, and still correct? | `examples/graph_suite/` | `cargo run --example graph_suite --no-default-features -- --brief` |
| How much do synchronous shapes gain, over real sockets? | `examples/phase2.rs` | `cargo run --release --example phase2 --no-default-features --features std` |
| Is the scheduling argument right? | `verify/Schedule.lean` | `cd verify && lake build PsyncVerify` |
| Is it right against a server, relative to a spec, or another client? | `verify/World.lean`, `Shared.lean`, `Snapshot.lean` | `cd verify && lake build PsyncVerify` |
| Is *this* schedule safe? | certificates, `verify/Cert.lean` | `scripts/certify.sh` (regenerate `verify/Certs.lean`), then `cd verify && lake build GeneratedCerts` |
| Do the book's examples still run? | `psync-graph/examples/`, `verify/Tutorial.lean`, the reports in the book | `cargo test -p psync-graph --features cli`; `cd verify && lake build PsyncVerify`; `scripts/check-book-examples.py` |

## Analysis decisions: `psync-graph` unit tests

Run `cargo test -p psync-graph --no-default-features --lib` to check the library
without the optional CLI. Then run `cargo test -p psync-graph --features cli --lib`
to include source-location tests. The touch-checking fixtures use CLI helpers to
locate functions by line number, so they require `cli`; the template-matching test
runs in both configurations. CI runs both commands: passing one configuration
does not establish that the other compiles.

These tests run the analysis on a function built with `syn::parse_quote!` and assert on the
report. They do not compile or run the generated code, so they are fast and precise about *why*:

```rust,ignore
#[test]
fn files_and_services_order_conflicting_awaits() {
    let r = report(
        Options::default(),
        syn::parse_quote! {
            async fn f(api: &Api) -> Result<(), E> {
                tokio::fs::write("cfg.toml", b"x").await?;
                let s = tokio::fs::read_to_string("cfg.toml").await?;
                let o = tokio::fs::read_to_string("other.toml").await?;
                api.delete(name).await?;
                Ok(())
            }
        },
    );
    // ... assert on edges(&r): the write and the read of cfg.toml are ordered,
    //     other.toml is free
}
```

`report` and `edges` are helpers in `psync-graph/src/tests.rs`, with two shorter ones for
the first region: `edges_of(f: syn::ItemFn) -> Vec<(usize, usize, String)>` (each edge as
`(from, to, reason)`, statements counted from 0) and `edge(&edges, from, to) -> Option<&str>`
(the reason of one edge, if there is one). The report has everything
`explain` prints: regions with nodes, edges and their reasons, levels, barriers with reasons, and
loops with refusals.

## A test receipt

A **receipt** is what you report when you say the tests pass: the revision (`git rev-parse
HEAD`), each command, and that command's own exit status. It is a conjunction. Each command
must exit 0 at that revision, and one passing command says nothing about another. A **clean
tree** (`git status --porcelain` prints nothing) is a separate claim: it says the revision is
all that was tested, not that the tests passed.

Three things break a receipt without anyone noticing:

- **A shared exit status.** In `cmd1 && cmd2 | tail`, or a script whose last line succeeds, the
  status you see belongs to the last command. Capture each status right after its command, and
  never pipe a test's output.
- **One feature set standing in for another.** `--no-default-features --lib` and
  `--features cli --lib` build `psync-graph` twice, with different code. Each has its own
  status (see [Analysis decisions](#analysis-decisions-psync-graph-unit-tests)).
- **Generated files read as changes.** The fixture's tests run `cargo` inside
  `psync-check/tests/fixtures/`, which writes a `Cargo.lock` in each fixture workspace.
  `.gitignore` excludes them with `psync-check/tests/fixtures/**/Cargo.lock`, so a tree that was
  clean stays clean after the tests. Any other new file after a test run is a real change.

A script that writes a receipt keeps every status:

```bash
#!/usr/bin/env bash
set -u
echo "HEAD=$(git rev-parse HEAD)"
cargo test -p psync-graph --no-default-features --lib > nofeat.log 2>&1; nofeat=$?
cargo test -p psync-graph --features cli --lib > cli.log 2>&1; cli=$?
(cd psync-check && cargo test) > check.log 2>&1; check=$?
echo "nofeat=$nofeat cli=$cli check=$check"
test -z "$(git status --porcelain)" && echo clean || echo dirty
[ "$nofeat" = 0 ] && [ "$cli" = 0 ] && [ "$check" = 0 ]
```

Its last line is the script's status, so the script fails when any command did. It runs
without `set -e`, so a failing test does not stop the others from being run and reported.
`scripts/check-test-docs.py` checks, in CI, that this chapter still names both `psync-graph`
commands exactly as CI runs them and the `.gitignore` rule as the repository writes it.

## Formatting

A file is **formatted** when `rustfmt` would leave it unchanged. Formatting is not a test of
behaviour: it keeps diffs about what changed, not about where a line wrapped. CI checks it first,
for both the workspace and `psync-check`, which is a separate crate with its own lockfile:

```bash
cargo fmt --all --check && cargo fmt --check --manifest-path psync-check/Cargo.toml
```

`--check` prints the diff and exits 1 instead of rewriting. Run the same commands without
`--check` before you commit. The second command runs from the repository root on purpose: there
the stable toolchain's `rustfmt` applies, while `psync-check`'s pinned nightly is installed
without it.

## Behaviour: `tests/graph.rs`

These tests compile real annotated functions and run them on psync's `Executor`. Time is counted
in executor polls, so the tests are deterministic. The helper `io(ticks, value)` is a future that
stays pending for `ticks` polls and records how many are in flight. `run(future)` returns the
output, the polls taken and the peak in flight. A typical test writes the function twice, plainly
and with `#[graph]`, and asserts three things:

```rust,ignore
#[test]
fn tree_overlaps_independent_waits() {
    let (seq, seq_polls, seq_peak) = run(sequential_tree());
    let (par, par_polls, par_peak) = run(graph_tree());
    assert_eq!(seq, par);                                  // 1. same result
    assert_eq!((seq_peak, par_peak), (1, 4));              // 2. the concurrency it should have
    assert_eq!(seq_polls, 7 * T as usize + 1);             // 3. the time it should take
    assert_eq!(par_polls, 3 * T as usize + 1);
}
```

For exits, test that the *same error* comes back when several statements fail. For effects and
barriers, test the *order* of side effects, for example by pushing to a shared log and comparing
logs. A test that only checks the result would pass for a rewrite that does nothing.

## The driver: the fixture

`psync-check/tests/fixtures/hidden` is a small workspace (`app` and `helpers`) whose functions
hide effects where the macro cannot see them. `tests/fixture.rs` runs `cargo psync check`,
`check --facts`, `build` and `fix` on it, and asserts on the findings files:

- **each finding**, by kind, function and message;
- **the total**, so a new false positive fails the test;
- **with facts**, which functions become sequential and which gain concurrency, and that
  [Scheduling with compiler facts](../safety/facts.md) says the same;
- **gates**, that a helper writing the path it is given is compared at run time, and that one
  file under two names still runs in order (`passed_paths_are_gated_at_run_time`);
- **`consistency = "strict"`**, that the check fails where an overlap relies on other clients;
- **certificates**, that `psync-cert` and the check agree on which file pairs are premises;
- **fix**, how many hints it inserts, and that the result checks clean.

When you add a case, every one of those numbers may change, and each change should be one you
can explain. [Adding an effect rule](./effect-rule.md) and [Adding a check](./check.md) show
complete examples. The test compiles the fixture from scratch, so expect about a minute.

## Real-world shapes: `graph_suite`

Each shape is a function reconstructed from an open-source project, with its I/O replaced by
timers of realistic latency. The `example!` macro in `show.rs` compiles the function twice, as
`#[psync::graph(off)]` and `#[psync::graph(options)]`, and the suite checks that both give the
same result before it reports the speedup:

```rust,ignore
example! {
    origin: "kube-rs/kube  kube-client/src/discovery/mod.rs  Discovery::run  (infra-08)",
    pattern: "P3 per-item chains",
    summary: "list the API groups, then query each queryable group one after another",
    options: (bound = 16),
    call: |f| f(Discovery { /* .. */ }),
    async fn run(mut discovery: Discovery) -> Result<usize, String> { /* the original code */ }
}
```

Add the module's `example()` to its file's `examples()` list. Keep the code as close to the
original as the stubs allow, and cite the file and function in `origin`. The suite's geometric
mean (about 2.7×) is quoted in the book, so update [Sixteen real-world shapes](../case-studies/graph-suite.md)
when it changes.

## Proofs

A new theorem goes in the module of `verify/` it is about (`Schedule.lean` for the scheduling
argument, `World.lean` for specs, `Shared.lean` and `Snapshot.lean` for other clients), with a
docstring that begins with its statement in LaTeX and says in words what it means for psync. A
new module is added to the `roots` of `PsyncVerify` in `verify/lakefile.lean`. It must contain no
`sorry`. Lean prints a warning for each one, and CI runs `lake build PsyncVerify
GeneratedCerts`. The proofs use only Lean's core library, so nothing is downloaded. Update the
theorem table in `verify/README.md` and in [Proofs](../foundations/proofs.md).

## The book's examples

A Rust example in the book that is directly followed by a `text` block holding a report (one
that starts with `region`) is checked in CI. `scripts/check-book-examples.py` runs `psync-expand`
on the example and compares its explanation with the block, line for line. When a change to the
macro changes a report, run the script, and paste what it prints into the chapter. If the report
belongs to a function the book does not show, show the function. A reader must be able to
reproduce every report.

Exercise variants and inline answer quotations need their own check: the adjacent-block rule
does not select them. Run `cargo test -p psync-graph --features cli --test book_answers`.
`psync-graph/tests/book_answers.rs` reads the Markdown listings, applies the exercise's requested
edits, invokes `psync-expand`, and requires each selected quotation in both the book and its
fresh output. It also checks structural facts such as the JSON chains and levels. Missing
source, elided function bodies and removed quotations fail. Add a case when an exercise starts
quoting a report; this is an explicit inventory, not an automatic audit of every prose answer.
The suite currently covers access, classification, reading the report, scheduling, patterns
answer 1 and the ordered-chain example in proofs answer 5. It checks analyzer output, not
runtime behavior or the truth of a theorem. Its compiler-facts walkthrough also checks the
book's hand-written fact rows against the CLI: complete facts add a conflict edge; renamed,
shifted and opaque calls lack a complete fact; changed arguments can retain the lookup key.
That checks the consumer, not the truth of a MIR summary. Both CI and `scripts/check-book.sh`
run it.

A chapter may also quote what an example prints, as `foundations/dataflow.md` quotes
`cargo run -p psync-graph --example dataflow`. `scripts/check-book-outputs.py` runs each example
listed in its `OUTPUTS` table and checks every `text` block whose first line the example prints:
each quoted line must appear in the output, in order. A chapter may leave lines out, but may not
change one. `OUTPUTS` also records how many blocks quote each example, so a block whose first
line goes stale fails the check rather than silently dropping out of it. When you quote a new
example's output, add the chapter, its `cargo run` arguments and its block count to `OUTPUTS`.

Before you push a book change, run every book check with one command:

```text
scripts/check-book.sh                     # mdbook build, then links, then examples
BOOK_SKIP_BUILD=1 scripts/check-book.sh   # check the existing book/book without rebuilding
```

It stops at the first failure and exits nonzero. It never pipes a step's output, because
`mdbook build | tail` reports the exit status of `tail`, so a failed build would look green.
The link checker reads only each page's `<main>` element; a link in the page chrome is not
checked.

## Exercises

1. Which suite answers each question? (a) A new hint should remove one edge. (b) A rewritten
   function must return the first error when two statements fail. (c) The driver misses a write
   inside a dependency. (d) A real project's loop should now run 4× faster.
2. A test of a rewrite only checks `assert_eq!(seq, par)`. Name a wrong rewrite it would pass.
   What would you add to catch it?
3. Write a `psync-graph` unit test that `tokio::fs::rename("draft.html", "site.html")` orders
   later reads of both paths after it. Compare default options with `path_text`: what happens
   to a read of `about.html`, and why? Use `report` and `edge` from `psync-graph/src/tests.rs`.

<details>
<summary>Answers</summary>

1. (a) a unit test in `psync-graph`, on the report's edges; (b) `tests/graph.rs`, with several
   failing statements and the error compared; (c) the fixture, a new case in `hidden` and an
   assertion in `psync-check/tests/fixture.rs`; (d) `graph_suite`, with an `example!` cited to
   the project.
2. The identity: a rewrite that changes nothing returns the same result. So does one that runs
   two writes in the wrong order, if the result does not show it. Assert the concurrency (peak
   in flight, polls taken) to catch the first, and compare a log of side effects to catch the
   second.

**3.** Indices count the statements of the region from 0:

```rust,ignore
{{#include ../../../psync-graph/src/tests.rs:rename_exercise}}
```

This is the unit test in `psync-graph/src/tests.rs`, included directly so the answer stays
identical to the test CI runs. The reads are syntax used to inspect the dependency graph;
this test does not execute a rename or try to read the removed source file. Removing either
path's effect must fail its matching assertion in `path_text` mode.

By default, `owned_files` is enabled: different path strings may name the same file through
links, so this function keeps the `about.html` read ordered too. Explicit `path_text` uses
path spellings as the disjointness premise; only there does this test expect no edge to
`about.html`. This opt-in does not prove that the paths name different files. See
[file identity checks](../guide/concepts.md) before using it in an application.

</details>

## Known link defects are exact exceptions

An exception in `scripts/book-links-known.txt` names one generated source page and one
broken link, separated by `: `. For example, `chapter.html: missing.js` excuses only
`missing.js` from `chapter.html`; another broken link still fails. Keep exceptions for
upstream generated output, with a comment explaining their origin.

Every record must be valid before the checker considers whether its source page exists.
The source must be a canonical relative `.html` path: no leading slash, `..`, repeated
separators or `./`. The link must be nonempty. Thus `missing.html` without `: link`
fails even in a partial build without that page. A well-formed record for an absent page
is inactive, allowing a book-only build to omit the API reference. Once its page is
present, the exception must match a current defect; a fixed link makes the entry stale
and the checker asks you to remove it.

Run the offline controls from the repository root:

```text
rustc --edition=2021 --test scripts/test-book-links.rs -o /tmp/psync-book-links
/tmp/psync-book-links
```

The malformed-record control also tries a valid inactive exception, an exact current
defect and a different broken link. To check that it bites, run it against the old
checker: it must fail because that checker silently ignores the malformed record.
These are executable regression tests, not a formal proof of the checker.

## What you can now decide yourself

- Which suite a test belongs in: the question it answers picks it.
- Whether a test bites: break the code it is about, and watch it fail, for the reason it names.
- Which numbers a change may move (findings, hints, speedups, the book's counts), and whether
  you can explain each one.

## Where to start reading

- Koen Claessen and John Hughes, *QuickCheck: a lightweight tool for random testing of Haskell programs*, ICFP 2000: properties instead of examples.
- Richard DeMillo, Richard Lipton and Frederick Sayward, *Hints on test data selection: help for the practicing programmer*, IEEE Computer, 1978: mutants: does the test bite?.
- Yue Jia and Mark Harman, *An analysis and survey of the development of mutation testing*, IEEE Transactions on Software Engineering, 2011: mutation testing, surveyed.

Forward from DeMillo, Lipton and Sayward, the survey by Jia and Harman is the hub.
