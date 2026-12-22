# A stack of drafts that never reached CI (#1852)

## See it how it is

Panini's psync work for Dec 8–22 was a chain of draft PRs (#119 → #126 → #130 → #132 → #133). The chain sits on
`panini/1808-vec-framing-20261222`, and that branch has no PR. `rust.yml` runs only for pull requests into `main`, so
none of the 240 commits ever ran in hosted CI. Each board activity was closed on local `trs` gates. I had assumed
that "a draft PR exists" meant "CI checked it".

**Measured:** `git merge-tree` onto `main` 819480a is conflict-free (tree b560521). **Tested:** the first hosted run
on the trial merge (PR #134, run 51163359122) passed playground, redis-table, etcd and psync-check. It failed two
gates that the local gates never ran:
- the rustfmt gate (`tests/lean_gates.rs`; fixed here);
- `scripts/check-verify-docs.sh` (20 Lean roots undocumented in `verify/README.md`, including LoopPipe*,
  LoopReplay, CharonReplay* and Stream*).

The build job stops at its first failing step, so steps after fmt had not yet run.

## See it better than it is

The useful question was "which CI gates has this commit actually passed?", not "is the PR open?". An empty
`statusCheckRollup` on a PR is a measurement: no checks ran.

## Make it how you see it

Done: trial branch `panini/1852-land-trial-20261222` and draft PR #134 to `main`, plus three fixes:
- the fmt fix (59937a9);
- the 20 roots documented in `verify/README.md` (4cbdcc1; `check-verify-docs.sh` OK, 64 roots);
- `lean_wrapper_deadline` (39b7ba4). Run 51165632959 read the killed producer once from `/proc` and saw `R`.
  SIGKILL lands asynchronously on a busy task on another CPU, and the producer was reaped moments later. The test
  now polls up to 2 s for `Z` or gone. **Tested:** 20/20 local passes. A mutant without the process-group kill
  still fails with "producer survived".

**Tested:** hosted run 51167333095 on exact head 39b7ba4 passed all six jobs (build, lean, psync-check, etcd,
playground, redis-table). PR #134 is 244 commits ahead of `main` and 0 behind.

Landing plan: land #134 itself with a merge commit, once it leaves draft and its exact head is green. This keeps the
history of all 240 stack commits, and its head is the only tree that hosted CI has checked. Retargeting #119 would
not work: its chain bases on a branch with no PR, #126 is CONFLICTING against #119's head, and five more PRs would
need CI runs. After #134 lands, close #119/#126/#130/#132/#133 as superseded, with a link to it. A merge needs a
green exact head and the post-2026-12-20 rule ("merge on green only"). This activity merges nothing.
