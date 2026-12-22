# Missed: offline dependency resolution before verification

**Tested:** plain-r1 job `j261222061100459-4143318-0` exited101. All positive
native state tests passed; the reset mutant failed the same test. Every formal
invocation failed before checking the fixture: the local offline index selected
`pin-project-lite 0.2.18`, marked yanked, via uuid's target-specific dependencies.
No Prusti verification or internal error occurred. This is no result on Vec.

**Construal:** I took an earlier successful offline run for evidence that the
same resolver inputs remained usable. The question “did the verifier reach the
fixture?” caught this through the missing Checking/diagnostic receipts. A bounded
online index refresh is the next experiment; it changes no contract or gate.

# Missed: capacity purity was assumed

**Tested:** plain-r2 reached Prusti after the bounded online refresh, but the
capacity-bearing cases were rejected with `[Prusti: invalid specification]`:
`Vec::capacity` is impure in pure code. Contracts are explicitly skipped there.
The diagnostic gate exited101, retained as a miss rather than relaxed to pass.

**Construal:** I took an ordinary read-only Rust accessor for a declared pure
specification function. “Which installed specification makes this call pure?”
would have caught the premise. Boundary-r1 removes that invalid premise, checks
an identity first, and tests a scalar usize bound and local snapshot separately.
