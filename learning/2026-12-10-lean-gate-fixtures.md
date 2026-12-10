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
