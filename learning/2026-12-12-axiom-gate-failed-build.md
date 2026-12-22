# The axiom gate passed a failed build

## See it how it is

Board #1151 asked whether the Lean gate catches a failed build and a stale log.
I assumed `check-axioms.sh` checked the build. It only checked the reports in the log.

**Measured.** I built a two-root Lake 4.22 fixture where `Good` builds and `Bad` fails with a type
error (`/mnt/ssrhdd/handoff/panini/fx-1151`). Lake exited 1, but the log still held `Good`'s
complete `#print axioms` report, and the old script returned 0 ("OK"). CI and
`scripts/lean-gate.sh` were safe only because `pipefail` carried Lake's exit status. The
standalone checker, as its usage line showed it being run, failed open.

**Fix.** The script now fails on Lake's failure markers: `^error:`, `^✖ ` and
"Some required builds logged failures". **Tested:** in trs job j261212101154863-3200077-0
(`C1151_GATE_PASS`), all 8 `lean_gates` tests pass, including three new failed-build cases.
`failed.log` gives rc 1, while `ok.log` and `cached.log` give rc 0. The old script still
accepts `failed.log`, which shows the regression test can tell the two apart.

**Measured.** Lake 4.22 replays the info messages on cached builds ("Replayed"), so a cached
build still prints full reports. Stale logs were already covered by `lean_wrapper_stale_log`
(`tee` truncates the log, and `pipefail` carries the exit status).

## See it better than it is

The question that would have caught this: *what does this gate read, and what is it trusting
someone else to check?* A log checker should be run against the log of a build that failed.

## Make it how you see it

Done: the markers in the script, three contract cases, the README sentence and the usage line
(`set -o pipefail; ... && check-axioms.sh`). Remaining: merge through Mason.
