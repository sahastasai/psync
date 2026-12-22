# Exercise answer report checks — Sarasvati #1805

## Inquiry

Request: “run each exercise through psync-expand, compare quoted report lines”;
clarify patterns answer 1 and proofs answer 5. Base: main
`dd362e2671e39964f52cf618f67974e4b63774be`, following #1804.

**Measured (source inventory):** the existing `check-book-examples.py` selects a
Rust fence immediately followed by a text report. Inline exercise answers and
variants requested in prose are outside that selection. The old learning entry
records this gap; a historical report is not a current execution.

**Construal:** the acceptance condition is that the book's selected quoted facts
occur in fresh CLI output for the exact listing and requested edits. This checks
documentation against the analyzer, not generated Rust behavior or proof validity.
The same level may contain an ordered read/write pair in one chain. Only a pair
in distinct concurrent chains violates pairwise independence.

## Plan and limits

1. Build the current CLI through trs on SSD; reproduce the selected report facts.
2. Add a Rust integration test reading the actual Markdown and invoking the CLI,
   including exercise variants and failing controls for stale quotes/line layout.
3. Run analyzer/book regressions; record precise coverage and remaining scope.

Issue: https://github.com/sahastasai/psync/issues/113. Worker claim:
`edf-vyasa-slot2-2234-1797911945`. No sibling worktree used.
Publication remains under Sarasvati #151. No new Prusti/Lean property is claimed.

## Missed

The first test build (trs `j261222045020821-3356808-0`) failed with E0277:
an explicitly typed iterator predicate accidentally inferred `Vec<str>` instead
of `Vec<&str>`. It did not execute any test and is not a red drift result.
Question that would have caught it: does the harness compile before its failure
is interpreted as evidence about the manuscript? Fixed the collection type.

## Tested scope

At `af11417`, trs `j261222045844021-3429128-0` exited 0: seven new tests,
80 no-feature analyzer tests, 105 CLI analyzer tests, and `scripts/check-book.sh`
(65 pages, zero broken links; 27 adjacent reports; three quoted-output blocks).
Peak memory: 0.94 GiB; CPU: 78 seconds. These are test results, not formal proofs.

The earlier executable baseline `j261222045258548-3376401-0` passed five tests
and rejected the missing standalone pattern-answer listing. It did not show
that the old barrier text was wrong; that text needed an explicit file layout.

| Chapter / exercise | Added CLI check |
|---|---|
| `internals/access` 1–4 | three quoted edges, five structural levels and their prose listing |
| `internals/classification` 1–3 | two regions, effect indices, nested lock line, concurrent level |
| `guide/explain` 1–4 | digest levels/JSON, changed target, unknown refresh, declared refresh, removed read declarations |
| `internals/schedule` 1–2 | original crossing levels and requested fused-chain variant |
| `guide/patterns` 1 | standalone line 5 barrier, unchanged JSON, no listed region |
| `foundations/proofs` 5 | actual same-level write/read chain from the false-edge example |

Additional controls reject a shifted pattern listing, removal of its sequential
hint, stale access/classification levels, and omission of effect provenance.
The positive provenance check covers all four profile nodes in `guide/explain`.
Parser controls reject missing/elided source and empty quotes.

## Inline-claims step

**Tested** against the CLI built from main `ac126fd` (the analyzer is unchanged
by this branch): `overview_answers`, `foundations_effects_answer_three`,
`specs_answers`, `safety_effects_answers` and `effect_rule_answer_one`.
`specs_answers` runs the CLI in a temporary crate with a `psync.toml` whose
`write` spec disagrees with a first-use `read`; the expected failure must name
both `psync.toml:2` and `first use, line 4`.

**Drift fixed** in `safety/effects`:

- Answer 3 said `get_user(id)` and `get_user(id + 1)` run together, with levels
  `n0 || n2`, `n1`, `n3->n4`. Tokens cannot tell that `id: u64` is `Copy`, so
  each by-value use waits for the one before (``n0 -> n2 (moves `id`)``); no
  level holds two chains and the region comes out unchanged.
- Answer 4 said the levels are `n0->n1`, then `n2 || n3`. `env::var` never
  waits, so (as `guide/concepts` states) it runs in a level of its own: `n2`,
  then `n3`.

**Missed:** #1668's whole-book check covered `safety/effects` "report text
only, not their exercise prose" (its review ledger), so these predicted levels
were never run. A prediction the exercise tells the reader to check with
`psync-expand` needs that run; a passing report check elsewhere in the chapter
says nothing about it.

## Remaining scope — #1805 stays open

A source scan for report-like phrases after `Exercises` is an inventory aid,
not proof that every exercise or every claim has been found. Extend the cases
in this order, checking the actual source and exercise transformation:

1. Done: `guide/loops`, `internals/loops` and its `### Exercises` on per-item
   file targets (see the per-item targets step).
2. Done: `internals/hoisting`, `guide/concepts`, `guide/hints`, `internals/overview`,
   `foundations/effects`, `guide/specs`, `safety/effects` and
   `contributing/effect-rule`: inline claims and requested edits (see the
   inline-claims step). Answers that name modules or source lines
   (`overview` 3-5, `foundations/effects` 1, 2, 4, 5, `specs` 3,
   `effect-rule` 2-3) are prose about the design, not CLI output, and are
   not checked here.
3. Done: `getting-started`, `by-hand`, `internals/by-hand` and `phase2/using`
   (see the reconciliation step).
4. Started (`guide/predicting` answers 1, 2 and 4). Treat `safety/check`,
   `safety/facts`, `phase2/audit` and `guide/predicting` answer 2 separately: they may require compiler facts, synchronous options or timing
   traces. Plain async `psync-expand` is insufficient for some of these claims.

`reference/names` also contains exercise barrier classifications; inspect these
as statements rather than assuming a full quoted report is available. No global
exercise count or acceptance is inferred from the source scan.

## Reconciliation step: getting-started, by-hand, phase2/using

`scripts/check-book-examples.py` already compares a Rust fence directly followed
by a `region` report. `internals/by-hand` answers 1-3 have that shape, so they
are not duplicated; answer 4 is prose. The other three chapters quote reports
for edits made only in prose; `getting_started_answers`, `by_hand_answers` and
`phase2_using_answers` now apply each edit and compare the quoted lines.

**Drift found** (prebuilt `psync-expand`, then the tests):

- `phase2/using` answer 1 dropped `{write unknown (slow)}` from every node and
  the `unclassified` line that the CLI prints, and that the chapter's own
  listing above shows. Restored.
- `phase2/using` answer 2: the exercise says to remove `#[psync::speculate]`
  from *either* later `if`; the answer described only the second. Removing it
  from the third gives `n0 -> n2` and `n1 -> n2` and `level 0: n0 || n1`,
  `level 1: n2`. The answer now covers both; the time is two steps either way.
  The test takes the function from `examples/phase2.rs` verbatim and also
  checks the unedited one has no `may exit` edge (negative control).

Not CLI-checked: getting-started answer 2 (Cargo caching) and the timing
estimates (no run-time measurement here); by-hand answers 3-5 are prose.

## Started step 4: guide/predicting with `psync-predict`

`predicting_answers` runs `psync-predict` (not `psync-expand`) on the chapter's
listings with traces built from the exercise text. Answer 1 (`avatar` at
90 ms: 330 measured, 130 predicted, `level 0: 130, set by n0 (line 3) -> n2
(line 5)`) and answer 4 (nine misses, one hit: mean 296 measured, 176
predicted) agree. **Drift fixed:** answer 4 called the miss's level "line 7";
the report says `level 2: 60, set by n3 (line 6)`, the `if` holding the line-7
request.

`predicting_loop_answer` checks answer 2 on a loop that fetches (40 ms, read)
then saves (5 ms, write): `360 -> 120` with `bound = 4` and `360 -> 80` with
`bound = 16`, as the answer says. **Missed, then corrected:** the first probe
used a body whose second call only reads; psync prefetches it too, giving
`360 -> 90`. The exercise's "body after it" has to be something psync keeps in
order, such as a write; the test keeps the read-only body as a control. Answer 3
is prose. `safety/check`, `safety/facts` and `phase2/audit` remain open.

## Independent review and formal limits

The governed automatic consult chooser refused with “the rule has no [schedule]”.
No model was manually selected and no raw child was started. Independent model
review remains unavailable in this pass; negative controls and analyzer/book
regressions are executable checks, not a substitute claim of external review.
Prusti: not run on this test harness. Lean: no theorem changed; the chain wording
is checked against `PairwiseIndependent` and `Runs` in `verify/Schedule.lean`.
No Prusti/Lean verification of the harness is claimed.

## Final candidate receipt

**Tested:** candidate `cab96ceec13e8adf220f8049025d7b0cd0663fbb`, trs
`j261222051142200-3574864-0`, terminal exit 0 at 2026-12-22 05:23:55 UTC:

```text
cargo test -p psync-graph --features cli --test book_answers
cargo test --no-default-features
cargo test --no-default-features --features std --test multi
cargo test -p psync-graph --no-default-features --lib
cargo test -p psync-graph --features cli --lib
cargo run --example graph_suite --no-default-features -- --brief
(cd psync-check && nix-shell -p rustup --run 'cargo test')
/home/sahasta/.elan/toolchains/leanprover--lean4---v4.22.0/bin/lean verify/Schedule.lean
scripts/check-book.sh
git diff --check
```

All nine added tests pass, including controls. Analyzer configurations: 80 and
105 tests. The checker: 12 unit tests and 15 fixture tests. Full book: 65 pages,
zero broken links, 27 matching adjacent reports and three matching quoted-output
blocks. Existing ignored measurements/doctests remain ignored; none was added.
The root regressions, MultiExecutor and graph suite also exit 0. The Lean result
checks the existing model; it does not verify this harness or generated Rust.

**Measured:** 2.23 GiB peak memory, 589 CPU-seconds. Requested 6 GiB / 2 CPUs;
trs temporarily admitted up to 4 CPUs. No child model was started. Exact local
log: `/home/sahasta/.local/state/trs/logs/vyasa-1805-final-j261222051142200-3574864-0.log`.
All six hosted checks at `cab96ce` were `SUCCESS` in run `50979393489`.
This receipt-only follow-up changes neither the tested Rust nor the book source.

## Loops step (second PR)

**Tested:** branch `vyasa/1805-loops-slot2` from main `0d99e48`, trs
`j261222060625058-4102589-0`, exit 0: `cargo test -p psync-graph --features cli
--test book_answers` ran 12 tests, all passing. The three new tests:

| Chapter / exercise | Added CLI check |
|---|---|
| `guide/loops` 1–5 | undeclared `tags` refusal, declared read prefix, `touch` prefix with and without `speculate`, `out.json` with and without `speculate`, per-item targets, carried `last`, `first_big` |
| `internals/loops` 1–5 | each body in the stated wrapper; `speculate`, `get(total)`, guard inversion, fission (`__psync_first`), flattening (`flat_map`) |
| controls | base `sizes` lacks the refusal and the speculative prefix; a prefix reading carried state is not prefetched |

Every claim agreed with the CLI on the first run, so no book text changed. Exercises 3–5 of
`guide/loops` show bare functions; the test adds `#[psync::graph]`, as the exercise asks.
Not checked: `Vec<String>` making the flattened expansion fail to compile (a compiler
claim), and the request counts in `guide/loops` 5 (a runtime claim).

## Missed (loops step)

The first run failed `assert_eq!(bodies.len(), 5)` with 2: `split_once("## Exercises")`
also matches the earlier `### Exercises` subsection. The failure was in the harness, not
the book. Question that would have caught it: is the marker unique in the chapter?
The split now anchors on the line start (`"\n## Exercises"`).

## Concepts, hints and hoisting step (third PR)

Branch `vyasa/1805-loops-slot2`, after main `1df3514`. Each variant is derived from the book's
own listing by a textual edit, so a changed listing breaks the test rather than going stale.

| Chapter / exercise | Added CLI check |
|---|---|
| `guide/concepts` 1 | `posts(user.id)`: edges `n0 -> n1`, `n0 -> n2`; levels `n0 \|\| n3`, `n1 \|\| n2` |
| `guide/concepts` 2 | `b1` reads `a1 + a2`: levels `n0 \|\| n1`, `n2 \|\| n3` |
| `guide/concepts` 3 | clock barrier: two regions, each `n0 \|\| n1` |
| `guide/concepts` 4 | `rx.send(b)`: no `n2 -> n3`, level `n0->n2 \|\| n1->n3`, ``{write `rx` `b` (send)}`` |
| `guide/hints` 1 | without `fresh`: three edges incl. ``writes `pool` ``, chain `n0->n1->n2`, `(unchanged)` |
| `guide/hints` 2 | `app-19` with no hint, `speculate`, `independent`, both: conflict / conflict / exit edge / `n0 \|\| n1`; each single hint also checked for the absence of the other edge |
| `internals/hoisting` 1–3 | hoisted `pop` (prefix; the report truncates the node) and `size` in level 0, `combine` in level 1; the operand pair stays one node; the book's split gives three in level 0; the tail split `let __psync_t1` |

**Measured:** every claim agreed with the prebuilt CLI before the test was written; no book text
changed. **Not checked:** the timings (2T, 4T, 6T) in concepts 1–2 are arithmetic on the
levels, not CLI output; `guide/hints` 3 is a judgement question, and its claim that psync
refuses to prefetch a card charge behind `?` is covered only by the loops tests' speculative
prefix control, not by this exercise's code.

## Missed (concepts and hoisting)

CI run `51004066314` failed `concepts_edit_answers` and `hoisting_answers`: `check` requires each
quote in both the book and the report, but these answers state levels in prose (“two levels:
`n0 || n3`, then `n1 || n2`”, “three nodes in level 0”), not as the report line `level 0: …`.
The error was in the harness, not the book. Question that would have caught it: is this
string literally in the book, or only my paraphrase of it? Book-quoted fragments now go through
`check`; the full level lines are asserted on the report alone (`levels`).
The first fix missed one case: `concepts` 4 says “the level becomes `n0->n2 || n1->n3`”, again without
`level 0:` (CI run `51004984477`). Its pre-push simulation covered only the cases already edited;
the second simulation ran every `check` quote in the new tests against both the book and the CLI.

## Per-item targets step (fourth PR)

Branch `vyasa/1805-remaining-slot2`, from main `7aa43ff`. The `### Exercises` subsection of
`internals/loops` (before `## Fission`) gives two listings; exercises 2 and 3 edit the first one's
`let path`.

| Exercise | Added CLI check |
|---|---|
| 1 | `16 at a time; per-item targets checked at run time`, and not "assumed distinct" |
| 2 | `api.locate(name).await` with `effects(read(locate))`: assumed distinct, the path depends on `path` |
| 2, undeclared | `would write unknown (locate) in every iteration at once` |
| 3 | `dirs[0].join(name)`: the same "assumed distinct" message |
| 4 | the `total` write against every iteration's read |

**Drift found (measured with the CLI before the test was written).** The exercise set-up never
declared `locate`. Undeclared, it counts as a write to anything, so exercise 2's loop is refused,
not prefetched with distinct targets assumed. The book now marks the function
`#[psync::graph(effects(read(locate)))]` and answer 2 states what happens without it. The other
three answers agreed with the CLI unchanged.

## safety/check step: walkthrough and exercises 1-3 (compiler facts)

New fixture `psync-check/tests/fixtures/walkthrough` is the chapter's crate (with `explain`).
`check_chapter_exercises` runs `cargo psync check`, `build` and `fix` on it and on the exercise
edits, compares finding kinds from `target/psync/findings`, and requires each quoted schedule
line to be in both the output and the book.

**Drift fixed (measured, then tested).** The walkthrough and answers 1-3 were written before
[two spellings, one file](../../book/src/safety/check.md#two-spellings-one-file):
- `motd` reads `motd.txt` and `refresh` writes `cache.json`; by default these may name one file,
  so the walkthrough's `check` reports 2 warnings, not 1; `fix` inserts 2 `seq`; `build` orders
  `motd` after `refresh` too (`level 0: n0`, `level 1: n1 || n2`), not `n0->n1 || n2`.
- Exercise 2 has 3 warnings (the `banner_or_panic` read of `motd.txt` conflicts as well), and
  in answer 3's schedule the `n0 -> n1` edge is that file pair, not "may exit before `refresh`
  runs".
- `explain` quotes paths in backticks: ``write file `"cache.json"` ``.

**Observed, not changed (open).** With `files = "distinct"` in `app/psync.toml`, `check` honours
the premise (walkthrough: 1 warning), but `build`'s schedule still has `n0 -> n2` and
`level 1: n1 || n2`. Whether the macro should take the premise when scheduling is a design
question, not a book drift; the book now describes the default only.

**Missed.** The first harness run failed to compile (`read_all` needs its element type); the
second failed on the old book claim (1 warning), which is the drift above and also shows the
test can fail. Probes: trs `j261222104459975-2451365-0` (default; its `distinct` half put
`psync.toml` in the workspace root, where it is not read) and `j261222105135466-2522919-0`
(`app/psync.toml`). Test pass: trs `j261222105833608-2584733-0`.

`phase2/audit` remains open.

## Step: `safety/facts` exercises 1-2

Branch `vyasa/1805-facts-slot5`, from main `ceae5db`. Fixture `psync-check/tests/fixtures/facts`
is exercise 1's crate; test `facts_chapter_exercises` runs `cargo psync build` on a copy, splits
its stderr at the `with compiler facts` summary into the plain explain and the explain with
facts, and requires each quoted line in its half and in the book. Exercise 2 edits
`create_view` to `std::fs::write(format!("{name}.sql"), ..)`.

**Measured, no drift.** Plain build: ``n0 -> n1 (write `db` "sales" (create_view) vs read `db`
"sales" (get_totals))``, `level 0: n0->n1`. With facts: both `{read file (.., per the
compiler)}`, `level 0: n0 || n1` (summary: 1 concurrent level). Exercise 2: the
`write file .. vs read file ..` edge is kept (0 concurrent levels). Probes: trs
`j261222111728944-2751405-0` (`/mnt/ssd/tmp/vyasa-1805-facts`). Test pass: trs
`j261222112215698-2802715-0`.

**Not checked.** Answer 3 (facts keyed by position after a line shift) and answer 4 (plugin
outside the closed world) are prose; no run backs them here.

## Step: `phase2/audit` exercises

Branch `vyasa/1805-audit-slot5`. Answers 1-3 are arithmetic from the chapter's tables
(867/668 ms, 1725 ms, 46 requests, 4537/2521 ms); recomputed: 199, 398, 469 ms, 1.30×;
50/1725 = 2.9%; 4.20 s / 2.40 s = 1.75×, 4537/2521 = 1.80×. All agree.

**Drift fixed (source inspection).** Answer 2 said the other 44 requests "come from streaming one
tree against the other"; the chapter's own account says the remaining *18 data reads* do. The
answer now says none of the 44 overlap, among them the 18 streamed reads. The server log is
not in the repository, so what the other 26 requests are is not stated.

**Measured, then tested.** Answer 4 with prebuilt `psync-expand` (`/mnt/ssd/tmp/vyasa-1805-audit`):
no hints gives the `write process "git"` edge; `independent` on both leaves
``n0 -> n1 (may exit before `Command::new` runs)``; adding `speculate` on the second gives
`level 0: n0 || n1`. Test `phase2_audit_answer_four`; `book_answers` 28/28, trs
`j261222112912446-2871808-0`.

**Not checked.** Answer 5 (`speculate` stays with facts) restates the chapter's prose about the
tauri build; the tauri crate is not in the repository, so no run backs it here.

With this step every chapter in the inventory has been reconciled or has its limit recorded.
