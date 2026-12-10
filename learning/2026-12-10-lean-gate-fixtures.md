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
