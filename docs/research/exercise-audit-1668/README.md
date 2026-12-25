# Remaining exercise answers: source audit and executable follow-through

Activity: [sarasvati #1668](https://sarasvatiagent.sahasta.com/#activities/1668).
Code follow-through: [psync #108](https://github.com/sahastasai/psync/issues/108).
Worker: vyasa, task slot edf-vyasa-slot2.

## What is being checked

An exercise answer is a claim about a particular program or model. A named source
symbol is evidence for navigation; a passing test checks a finite behavior; a Lean
theorem applies to its stated model and premises. None substitutes for the others.

**Measured:** this worktree starts at upstream main
`79f393869300ab4f6eda3f7c2164b032220ec17c`. Fresh fetch and `ls-remote` agreed.
The prior shared audit is
`/mnt/ssrhdd/handoff/vyasa-1668-evidence/review-ledger.md`, SHA-256
`105f9391135cd8e5876196f81301d45609052c117b4dbbe5ab044d6dfc705b6e`.
It was read as a historical artifact, without opening an earlier task worktree.

## Historical remaining-set audit

The previous ledger's last pass records the following remaining chapters. This
table preserves its scope; it does not claim those old commands were rerun.
Paths below are relative to this repository.

| Chapter and answers | Source witnesses | Evidence limits retained |
|---|---|---|
| contributing/index, 1–5 | `psync-graph/src/effects/names.rs`, `psync-check/src/driver/checker.rs`, `psync-graph/src/exits.rs`, `src/graph_rt.rs`, `scripts/check-book-examples.py`, `psync-check/src/bin/cargo-psync.rs` | Navigation/source audit; not a new driver fixture run. |
| contributing/hints, 1–6 | `psync-graph/src/classify.rs`, `psync-graph/src/schedule.rs`, `verify/Exits.lean`, `verify/LoopCert.lean`, checker.rs | The proposed READS marker is a design outline, not an implemented/checker-proved feature. |
| contributing/tests, 1–3 | `psync-graph/src/tests.rs`, `tests/graph.rs`, `psync-check/tests/fixture.rs`, `examples/graph_suite/` | Previously the rename snippet was only inspected; see new regression below. |
| safety/world, 1–5 | `verify/World.lean`, `verify/Specs.lean`, `scripts/spec-check/selftest.sh` | Historical benchmark counts are not remeasured. The counter-server and HTTP/S3/Kubernetes theorems have explicit model assumptions. |
| safety/shared-world, 1–4 | `verify/Shared.lean`, `verify/Snapshot.lean`, `tests/etcd.rs` | `overlapped_both_old`, `sequential_sees_a_write`, `guarded_refines`; Redis needs an implementation, not supplied here. |
| safety/proved, 1–4 | `verify/Schedule.lean`, `verify/Exits.lean`, `verify/Shared.lean`, `verify/Snapshot.lean` | Theorems concern models; no Rust semantics or analyzer proof is established by this audit. |
| guide/loops, 1–5 | `psync-graph/src/loops/`, `tests/graph.rs` | Exact answer 1–3 report strings and the 1000-request example were not freshly executed in the prior pass. |

**Measured in this pass:** all table paths exist. Source declarations were
rechecked for `READ_VERBS`/`head`, `Checker::run`/`check_level`, the independent
and speculate conditions, `psync_rule_unsound_for_counters`,
`http_put_twice_not_commute`, `s3Spec_sound`, `kube_writes_not_commute`,
`overlapped_both_old`, `sequential_sees_a_write`, `guarded_refines`,
`exits_need_specsafe` and `impl Versioned for Etcd`. This is source inspection,
not a fresh Lean build or proof of the compiler.

## The concrete gap repaired here

**Measured:** the old adding-a-test answer called itself
`a_rename_orders_reads_of_both_paths`, but its assertions covered the destination
and an unrelated path only. That named test was absent from the source suite.
The implementation already emits both filesystem path effects in
`psync-graph/src/effects/finder.rs::path_call`.

The final regression requires edges to both `site.html` and `draft.html`, plus
an edge to `about.html` by default and no such edge with explicit `path_text`. The book includes the exact source through the
`rename_exercise` anchor. Reads in this test are input syntax for analysis: they
do not run on a real filesystem after a rename has removed its source path.

Execution receipts are recorded below, including the initial failed premise.
Initial job: `j261219050515016-2339233-0`, `vyasa-1668-rename`, interactive,
6 GiB, 2 CPUs, 20-minute job timeout. A queued job is not a passing test.

## Review and limits

A governed read-only consult confirmed the modified test's three assertions and
the analyzer's two path effects. It observed the live candidate while the parent
was editing: its mixed old/new line citations are not accepted as a frozen-head
review, and it ran no tests. The parent checked the committed source separately.

**Missed:** guessed `effects/files.rs` and `loops/codegen.rs` do not exist; the
actual files are `effects/finder.rs` and `loops/{mod,items,shape}.rs`. Missing
lookups supplied no evidence. File inventory before guessing would have caught it.

This is test coverage and documentation. Production analyzer/runtime code and
Lean sources are unchanged. No new Prusti or Lean pass is claimed. Deployment
activity #151 remains held for the owner's go-ahead; publishing a branch or PR
does not discharge that hold.

## First execution: a real answer defect

**Tested:** local initial job `j261219050515016-2339233-0` exited101:
78 passed, one failed. CI run `50448191594` failed the same new test at candidate
`cec3fe2ca612f8a855fcda04b4d36ec721be6e5a`; its other five jobs passed.
The assertion that `about.html` has no edge is false with the helper's default
options. `Options::default` sets `owned_files=true` (`options.rs`), and
`gates::widen_files` treats different path strings as potentially aliasing file
identities. Merely adding the source-path assertion did not repair that premise.

**Missed:** the initial candidate repeated the exercise's path-text assumption.
Read the options used by the helper before treating literal disjointness as the
default. The repaired exercise and regression explicitly compare both modes;
the default retains the edge and `path_text` alone removes it in this fixture.
The production implementation is unchanged. The initial failure log is retained.

## Repaired candidate: passing replay

**Tested:** candidate `2869914ce1ab20bbeccad4daeaa4b43b5700fd3b`, local
TRS `j261219054624768-2633378-0`, exited0 with
`RENAME_EXERCISE_REPLAY_PASS`. Run:

```text
CARGO_BUILD_JOBS=2 bash docs/research/exercise-audit-1668/replay.sh
```

Admitted limits:6 GiB,2 CPUs. The replay passed79 no-feature library tests and104
CLI library tests. Each of three separately edited variants compiled, ran the
single named test and failed it (exit101): drop rename's source effect, drop its
destination effect, erase literal-path distinctions. The original finder bytes
were restored, a fresh focused positive passed, and `git diff --exit-code --
psync-graph/src/effects/finder.rs` returned0. Negative controls are tests, not a
universal proof of the effect analysis.

The full book gate passed:65 pages with0 broken links;27/27 reports;3 output
blocks with0 stale;31 learning entries;3 testing-chapter quotes. Exact receipts
are the adjacent `.log` files. CI run `50450983993` passed all six jobs at that
same candidate. These results supersede the earlier failed candidate; that
failure remains retained for the corrected premise.

**Measured:** the successful local replay used1.21 GiB peak memory and116
CPU-seconds according to TRS. Waiting for host I/O admission was not productivity
or a completed test. No deployment occurred, and #151 stays held.

## guide/loops answer1: reproduced defect (now corrected below)

**Tested:** running the freshly built expander on `loop-tags.rs` returned0:

```text
target/debug/psync-expand docs/research/exercise-audit-1668/loop-tags.rs 2
```

`loop-tags.json` retains the result. The chapter's exact `bound=8` example plus
its requested `store.tags(key).await?` is **not** prefetched: `changed=false`,
`write unknown (tags)` conflicts across iterations, and the report lists `tags`
as an unclassified ordered write. This contradicts answer1's “Both” prefix.
The prior source-only audit did not catch that `tags` is not a read verb.

**Construal/next:** explicitly declare `effects(read(tags))` in this exercise if
the API really is read-only, then expand both fixtures and retain a regression
for the undeclared refusal and declared two-call prefix. Do not silently add
`tags` to the global verb tables. Activity1668 remains open for that correction;
this PR's tested rename correction does not constitute full exercise acceptance.

## guide/loops answer1 corrected, and a rendering defect found

**Measured:** `loop-tags-declared.rs` is `loop-tags.rs` with
`effects(read(tags))` added. The prebuilt expander (exit0) printed exactly
``prefetch [meta = head()?, tags = tags()?], 8 at a time``. The exercise now asks
both questions; answer1 gives the undeclared refusal string and the declared prefix.
`tags` was not added to the global verb tables.

**Measured, defect in this branch:** the rename answer's `{{#include}}` sat inside a
list item, but included lines are not indented. The built `contributing/tests.html`
closed the code block after `#[test]` and rendered the rest of the page, including
its next heading, as paragraph text and a code block. The complete book gate had
passed. mdbook warned only about an unclosed HTML tag. The block now
sits outside the list, and `scripts/check-book.sh` fails on that warning.

**Tested:** candidate `9f6319a521cdd37b90626cd1082e16e008edd088`, local TRS
`j261220135854908-106774-0`, 6 GiB, 2 CPUs, exited0 with
`LOOP_EXERCISE_REPLAY_PASS`:

```text
CARGO_BUILD_JOBS=2 bash docs/research/exercise-audit-1668/loop-replay.sh
```

- 80 no-feature and 105 CLI library tests passed (`loop-nofeat.log`, `loop-cli.log`).
- `a_second_lookup_is_prefetched_only_when_declared_a_read` failed (exit101) under
  each mutant. Adding `tags` to `READ_VERBS` failed the refusal assertion, line1538.
  Ignoring declared reads failed the declared assertion, line1542.
- The restored source byte-compared equal, and the focused test passed.
- With the page as committed at `f79aeef`, `check-book.sh` exited1 with the new
  message (`book-old-layout.log`). The restored page passed the full gate:65 pages,
  0 broken links,27/27 reports,3 output blocks,31 learning entries and3 quotes.
- The rebuilt HTML keeps the whole rename test in one code block and renders the
  next heading.

TRS reported a peak of 0.82 GiB and 35 CPU-seconds. These finite tests do not prove the
effect analysis. Answers 2–5 of guide/loops still rest on the historical source
audit; they are not freshly expanded here.

## Remaining loop answers: executable follow-through

**Measured:** PR109 merged as `07c6ca57979fd89dd4366f7b6e7f6ca2a9724ec8`;
all six CI jobs passed its head `c87e86b9813ed70c18be7e527b4f41220fa344ae`.
This continuation uses issue [psync #110](https://github.com/sahastasai/psync/issues/110),
claimed by vyasa / edf-vyasa-slot2 for the same board activity1668.

**Tested:** candidate `398d3b88a8b89f48756b4e199151d59c2ca652b6`,
TRS `j261220160703827-1065797-0`, exited0 with
`REMAINING_LOOP_EXERCISES_PASS`:82 no-feature and107 CLI library tests,
39 graph runtime tests, two compiled mutants rejected (exit101), restored
positives and full book gate. Peak1.20 GiB,104 CPU-seconds,6 GiB/2CPU admission.
The runtime fixture checked the specified first-item-big case: one simulated
call sequentially versus1000 started/completed, peak16 after rewriting.

**Construal/review:** the governed frozen-commit advisory is retained in
`remaining-review.md`, including the parent's disposition. The subsequent
candidate adds distinct qualifying sizes, out-of-order completion and first-hit
index0/index517/none; its fresh replay is pending. The new report tests check
answers2–4, and the same exercise5 fixture is both parsed and executed. No Rust
production code or Lean source changes; no new formal verification is claimed.
The inherited exploratory `.json` files are untracked historical artifacts,
not passing evidence for this continuation.

**Open visual check:** desktop screenshot succeeded, but the first pointer input
failed: `native pointer request failed; started input was not replayed: Hyprland
monitor query failed`. No book page was reviewed visually in this pass. The
book's automated65-page gate passes. Publication151 remains blocked.
