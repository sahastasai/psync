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

Done: trial branch `panini/1852-land-trial-20261222` and draft PR #134 to `main`, plus the fmt fix.
Open: document the 20 roots in `verify/README.md`, rerun CI to read the later build steps, then pick a landing
shape (retarget #119, or one squashed PR with `docs/evidence/1816` thinned to its README and SHA256SUMS).
