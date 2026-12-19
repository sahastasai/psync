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

The new regression requires edges to both `site.html` and `draft.html`, plus no
edge to `about.html`. The book includes the exact source through the
`rename_exercise` anchor. Reads in this test are input syntax for analysis: they
do not run on a real filesystem after a rename has removed its source path.

Execution receipts will be recorded below after the admitted job completes.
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
