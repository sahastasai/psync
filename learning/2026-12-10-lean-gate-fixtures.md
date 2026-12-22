# Fail closed when an axiom report was counted but not inspected

## See it how it is

Tested (Sarasvati #556): the gate counted `depends on axioms` headers, but its
extraction regex required a complete list on one line. A fixture containing
`'unsafe' depends on axioms: [propext,` followed by `Extra.assumption]` on the next
line passed with exit 0. The new Rust contract test failed (exit 101) on the
original checker. This is a crafted parser counterexample, not evidence that a
shipped proof uses an unapproved axiom.

The gate now refuses a report without a complete same-line list and explicitly
rejects missing/unreadable logs. Tested: both Rust contract tests pass, including
10 axiom cases and 5 documentation cases; the saved #538 build log still passes
with 45 reports. Shellcheck and the real 29-root documentation gate pass.

## See it better than it is

What was taken for what? A counted report was taken for a parsed dependency list.
Ask: does every accepted report contribute its entire contents to validation?
Start with unsafe and truncated fixtures before trusting a gate's happy path.

## Make it how you see it

Completed: Rust process tests run automatically in the existing Cargo CI test
step; README describes the contract and rejects unsupported wrapped reports.
Accepted limit: this gate consumes textual Lean output, not a proof artifact.
Wrapped safe reports also fail; a future parser may support them only with
regression fixtures for unsafe and incomplete variants. Independent governed
consult timed out at 55 seconds; no independent approval is claimed.

## Wrapper process contracts (Sarasvati #561)

Construal: an allowed axiom report is independent of a successful producer and a
complete saved log. The wrapper requires all three stages to succeed. The new
Rust fixtures copy both real scripts into a temporary scripts tree, pin a fake
toolchain under an isolated HOME, and remove the inherited LEAN_BIN override.
They cover build exit 23 with allowed axioms, real tee failure (log is a
directory), default/custom target success and unknown-axiom failure. Assertions
check cwd, exact arguments, stderr capture and that a failed pipeline never
reaches the checker. No Lean or compiler changes.

See it better: use a directory for the failing log, because permission bits can
be bypassed by root. Accepted limit: fake lake checks wrapper composition, not
real toolchain compatibility or proofs. Tested: trs j261210132235616-2300980-0 compiled the standalone Rust suite
and passed all 3 tests (20 scenarios), exit 0. Isolated no-pipefail and
swallowed-tee mutants each fail the new wrapper test (Rust harness exit 101);
logs: handoff/panini/561-no-pipefail.txt and 561-swallowed-tee.txt. Formatting,
whitespace, bash syntax and the 29-root documentation gate pass. Governed
read-only consult timed out (55 seconds, exit 124); no independent review
result. Completed actions: regression contracts and documentation; accepted
limit: no new proof claims or real Lean build, because only test/docs changed.

## Interruption and log freshness (Sarasvati #853)

Construal: valid output is insufficient evidence of a completed current build.
The Rust fixtures now distinguish actual SIGTERM from an ordinary exit 143,
and seed a successful log before replacing the producer with an empty success
or a failure. They assert both wrapper status and exact replacement log contents.
The implementation scripts, compiler and Lean proofs are unchanged.

See it better: establish that the producer really died from a signal before
interpreting the wrapper's status; establish an actual prior success before
testing stale evidence. These controls keep the fixtures tied to the failures.

Tested: governed job `j261211143611112-3829331-0` ran
`bash /tmp/p853/check853.sh` and exited 0. All six standalone Rust tests passed.
The no-pipefail mutant exited 101 at `lean_wrapper_interruption` (observed 0,
expected 143); the append-log mutant exited 101 at `lean_wrapper_stale_log`
(observed 0, expected 1). These are named regression failures, not proof results.
The job log is retained at
`/home/sahasta/.local/state/trs/logs/p853-j261211143611112-3829331-0.log`.

Missed: the documentation gate initially failed because four existing roots had
no index entries. Assuming the existing index was complete hid that integration
issue; running the documentation gate before scheduling would have caught it.
Completed: the README now indexes LoopStampWindow, LoopStampBump,
LoopStampCounter and All, with their model contracts and implementation limit.
No production scripts or proofs changed. No Prusti or Lean verification is
claimed for these subprocess fixtures. Accepted limit: fake lake tests shell
composition, not real toolchain or proof correctness.

Governed read-only review attempt: timeout after 70 seconds, exit 124, without
a review result; no independent approval is claimed.

## Bounded fixture runtime (Sarasvati #869)

See it how it is: construal from `Command::output`: fake producers had no deadline,
and an inherited pipe could keep output collection waiting after a parent exits.
The Rust fixture runner now captures in regular files, polls with monotonic time,
uses a separate Unix process group, signals the group, and reaps the direct child
on timeout. Existing scripts and proof sources are unchanged.

Tested: trs `j261211155842882-219288-0` exited 0. All seven contracts passed.
The new control prints allowed axioms and then loops; the runner returns
`TimedOut` with a 300 ms deadline and the control checks completion within three
seconds. A mutant substituting `kill -0` for group termination fails the named
`lean_wrapper_deadline` assertion with a running producer (state R); the control
then kills that producer to avoid leaking its busy loop. Mutation output:
`/tmp/panini869-mutant.out`. Rustfmt, whitespace and all 35 documentation roots
pass. Governed read-only consult timed out after 65 seconds (exit 124); no
independent review or Prusti/Lean proof acceptance is claimed.

See it better than it is: a process exit, readable output, and descendant cleanup
are separate facts. Test cleanup itself by removing group termination, rather
than checking only the returned timeout error.

Make it how you see it: completed the helper, hanging producer control, mutation
and documentation. The continuation below records the error-path audit and the
exited-parent descendant control.
Accepted limits: Linux process groups and the system `kill` command; descendants
that deliberately escape the group and unbounded fixture output are outside this
model. This deadline applies to fake-toolchain tests, not real proof builds.

### #869 continuation: parent exit is not descendant exit

See it how it is: code review found that `try_wait()?` returned before cleanup on
an error. The runner now records that error, signals the process group, kills and
reaps the direct child, then returns the polling error. Direct-child kill errors
propagate instead of permitting an unbounded wait; timeout group-signal failures
return an I/O error rather than panicking. A normal exited group may make system
`kill` exit nonzero, so that status alone is not treated as a failed producer.

Tested: `bash /tmp/panini869-check2.sh`, through trs
`j261211161215635-294971-0`, exit 0: all eight Rust contracts pass, including a
parent that exits after starting a background `sleep` with inherited stdout and
stderr. The control checks exact output, return within three seconds, and a
stopped descendant. The `kill -0` mutant fails both `lean_wrapper_deadline`
and `fixture_exited_parent` (exit 101 each), with the failed controls killing
their surviving producers. Rustfmt, whitespace and all 35 docs roots pass.
Log: `/home/sahasta/.local/state/trs/logs/panini869-final-j261211161215635-294971-0.log`.

See it better than it is: parent status and descendant state need distinct
observations. File capture removes inherited-pipe blocking, but only the process
state check detects leaked descendants. Polling and OS kill-error paths were
reviewed, not fault-injected; this is a limit on the test evidence.

Make it how you see it: implemented cleanup-before-error and the exited-parent
control; documented and mutation-tested the observable contracts. Accepted
limits remain the system `kill` executable, Unix groups, and bounded fixture
output. The control does not establish behavior for descendants escaping their
group or a broken/hanging system `kill`. Governed read-only consult timed out
at 55 seconds (124); no independent review. `prusti: missing`, `lean: missing`
for this test-only helper; no source/proof verification acceptance is claimed.
Reflection: readable capture files establish neither process exit nor cleanup.

### #869 gate disposition (COMMON verification standard)

`prusti: not applicable`, `lean: missing`; the helper is tested, not verified.
Construal of scope: COMMON's Prusti scope is host/tool code. `Fixture::output`
is a test harness in `tests/`, and its behaviour is OS effects (spawn, `try_wait`,
group `SIGKILL`, file capture). Its only pure step is `elapsed >= limit`, too
small to extract as a separate contract. No Lean model of processes exists, and
CI's Lean job does not compile this file. Trust boundary: Linux process groups,
the system `kill` executable (itself without a deadline), and PID non-reuse
while the group has members. Signalling `-pid` after the leader was reaped and
every member exited could hit a reused group ID; this is construal, not tested.
Prusti was not run; its handling of integration-test targets is unmeasured.
