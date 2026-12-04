# Adding a check

A *check* is a warning (or a note) that `cargo psync check` prints when the code
`#[psync::graph]` generated does something the sequential code would not. All checks live in
`Checker`, in `psync-check/src/driver/analysis.rs`. This chapter shows how a check gets its
information, and walks through a real change: treating a callee that may panic as an exit.

## Definitions

- A **check** compares what the generated code does with what sequential code would do, and
  reports where they may differ.
- A **finding** is one report: a severity (warning or note), a kind (`conflict`,
  `speculative-write`, ..), the function, a span and a message.
- A **join** is one level as the driver reads it back: its chains, sorted by program order.
- A **gate** (`gated_by`) records that a chain waits, at run time, for an earlier chain whose
  targets turn out to overlap. The check exempts the pairs it covers.

## How a check sees the macro's work

The driver does not re-run psync's analysis. It reads what the macro *did*, from the generated
code's MIR, and compares that with what the compiled callees *do*.

1. **Markers.** The macro wraps each concurrent chain in
   `psync::__private::maybe_done_at::<LEVEL, ORDER, LAST, EXITS, EXIT_AT, SPEC, INDEP, _>(async { .. })` (in
   synchronous code, each job in `job_at::<..>(|| ..)`), and each
   prefetched loop prefix in `over_at::<LOOP, TERMINATES, SPEC, INDEP, ..>`. A chain that waits
   on a gate calls `gated_by::<ON, PAIRS>()` in its body. `Checker::markers` finds these calls
   in a function's MIR, reads the const generic arguments, and finds the body of the `async`
   block from the last type argument (`coroutine_of`). The result is a list of joins, each a list
   of `Chain { body, order, last, exits, exit_at, spec, indep, sync, span, gated_by }` sorted by
   program order, and a list of `Prefix { body, terminates, spec }`. `gated_by_of` reads a gate
   only if it compares at least one pair (`PAIRS > 0`).
2. **Summaries.** `self.analyzer.summarize(chain.body)` gives everything a chain may do:
   effects with their spans and call chains, `panics`, `opaque` callees.
3. **Comparison.** `check_level` looks at every pair of chains in a join, earlier and later in
   program order. `check_prefix` looks at a loop's prefix, and `check_interior` at shared
   `Cell`/`RefCell`/`Mutex`/atomic values.
4. **Reporting.** `self.report(severity, kind, function, span, message, note)` emits a rustc
   diagnostic at `span` (so it appears in the editor like any warning) and records a `Finding`.
   `write_findings` saves those findings to `target/psync/findings/`, where `cargo-psync.rs` prints
   the summary line, and `fix` reads each warning's suggested `#[psync::seq]`.

The macro's tags are the contract between the two halves. If you add a new hint or a new kind of
rewrite, give its marker the facts a check will need, as const generics, which cost nothing at
run time and survive into MIR.

## Worked example: panics are exits

**The gap.** The `speculative-write` check fired when an earlier chain was tagged `EXITS` (it
contains a `?`, `return`, `break` or `continue`) and a later chain writes. But a chain can also
stop the function by *panicking* inside a callee:

```rust,ignore
async fn parse_config() -> usize {
    std::fs::read_to_string("app.toml").unwrap().len()      // panics if the file is missing
}
async fn stamp_run() -> std::io::Result<()> {
    std::fs::write("run.stamp", b"1")
}

#[graph(calls = read)]
pub async fn boot() -> Result<usize, Error> {
    let n = parse_config().await;          // no `?`: the macro sees no exit
    stamp_run().await?;                    // runs alongside it
    Ok(n)
}
```

Sequentially, a missing `app.toml` panics before the stamp is written. With psync, the stamp may
already be on disk when the panic happens. The macro cannot know, because `unwrap` is in another
function. The driver does know: `parse_config`'s summary has `panics: true`. With
`cargo psync build`, the macro gets that fact and orders the two. But plain `cargo psync check`
said nothing.

**The test.** Add `boot` and its helpers to the fixture, and assert the finding in
`tests/fixture.rs`:

```rust,ignore
// A callee that may panic is an exit: the write after it is speculative.
assert!(
    app.findings.iter().any(|f| f.kind == "speculative-write"
        && f.function == "boot"
        && f.message.contains("may panic")),
    "{:#?}", app.findings
);
```

Also raise the total number of findings, add `boot` to the functions that facts make sequential,
and raise the number of hints `cargo psync fix` inserts. The fixture test pins all of these, so a
change in behaviour you did not intend shows up as a failure. It also reads the counts in
[Scheduling with compiler facts](../safety/facts.md), so update that paragraph too.

**The change.** In `check_level`, the condition becomes "the earlier chain exits *or panics*",
with a message that says which:

```rust,ignore
let panics = !earlier.exits && summaries[i].panics;
if (earlier.exits || panics)
    && !later.spec
    && let Some(w) = summaries[j].effects.iter()
        .find(|l| l.effect.writes() && l.effect.domain != Domain::Output)
{
    let how = if panics { "may panic" } else { "exits early" };
    self.report(Severity::Warning, "speculative-write", function, w.span,
        format!("psync starts this before knowing whether an earlier statement {how}, ..."),
        Some((user_span(..), "the earlier work that may exit".to_string())));
}
```

Reusing the kind `speculative-write` means `cargo psync fix`, `--deny` and the report need no
change. A new *kind* of problem would get a new kind string, and `cargo-psync.rs` would print it
like the others.

**On real code.** Run `cargo psync check` on a large project before and after. A check that
fires everywhere is worse than none. This one counts only explicit panics in your own code (the
driver does not count panics inside libraries, nor bounds or overflow checks), so it fires
rarely, and only where the fix is warranted.

## Exercises

1. In `boot`, mark the second statement `#[psync::speculate]`. Does `cargo psync check` still
   warn? Point to the line of `check_level` that decides.
2. Change `parse_config` to `let n = parse_config().await?;` (it returns a `Result` now and has
   no `unwrap`). Which message does the warning give, and why does the `panics` branch not apply?
3. `parse_config` reads the file into a buffer and returns `buf[3]`, which panics on a short
   file. Does the check fire? What would it take to make it fire, and what would that cost?

<details>
<summary>Answers</summary>

1. No: the condition includes `!later.spec`. `speculate` is the user saying the write may run
   before an earlier exit, so there is nothing to warn about.
2. "exits early": the earlier chain contains a `?`, so the macro tags it `EXITS`, and
   `panics = !earlier.exits && ..` is false. The message names the exit the macro already
   knows, and the panic branch only covers what the tokens cannot show.
3. No. The driver counts explicit panics in your own code (`panic!`, `unwrap`, `expect`, ..),
   not bounds or overflow checks. Counting those too would make almost every chain "may panic",
   so the check would fire on nearly every write after other work, and a check that fires
   everywhere gets ignored. The fix would be a separate, opt-in kind.
</details>

## Checklist for a new check

- Can the problem be seen from the markers and the summaries? If the check needs a fact the
  macro did not record, add it to the marker first, in `schedule.rs` or `loops.rs` and in
  `graph_rt.rs`.
- Is it a warning (behaviour differs from sequential code) or a note (worth knowing, often fine,
  shown with `--notes`)?
- Does the message say what psync did, what the callee does (`describe()` and `path()` of the
  effect), and which hint fixes it?
- Does `fix` know where to put the hint? `seq_fix` places it before the statement, or before the
  loop for a loop finding.
- Fixture test, real-code run, and the book: [Checking rewrites](../safety/check.md) lists every
  kind of finding.

## What you can now decide yourself

- Whether a problem can be a check: the markers say what the macro assumed, and the summaries
  say what the callees do. If neither shows it, the marker needs a new parameter first.
- Whether it is a warning or a note: does behaviour differ from sequential code, or is it only
  worth knowing?
- Whether a new kind string is needed, or an existing kind (and so `fix` and `--deny`) already
  fits.

## Where to start reading

- George Necula, *Translation validation for an optimizing compiler*, PLDI 2000: checking outputs.
- Al Bessey et al., *A few billion lines of code later: using static analysis to find bugs in the real world*, Communications of the ACM, 2010: deploying a checker.

Forward from Bessey et al., papers on *triage* of static-analysis warnings. [The literature, mapped](../literature.md#translation-validation) places this line among the others.
