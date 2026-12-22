# Panini slot2: Sarasvati #1813

**Tested:** owned identity and local identity snapshot pass Prusti; intended
identity-negation assertion fails. Owned push returned-length/bounded-length
postconditions fail101; local push snapshot fails assertion101. Reset fails
postcondition101 and exhibits native length decrease. Six nonmutant fixtures each
pass9 native states. Actual generated push contract has permission/inhabitedness
postconditions without a length relation. Independent audit passes7 fixtures and
26 corrupt-receipt controls. No pending jobs.

[Evidence and reproduction](docs/evidence/1813/README.md),
[verification ledger](docs/evidence/1813/VERIFICATION.md),
[learning](learning/vec-owned-framing-1813.md).

## Blockers

**Prusti push length: fail. Lean: missing.** Original replay/value/termination,
Rust-to-Lean refinement and gen_ok remain open. The observed boundary also occurs
for owned state; no borrowing-specific cause or soundness theorem is claimed.
No new library trust is authorized by this investigation.

Final native/formal lock snapshots omit formal-only dependencies visible in build
logs. Source/result reproduction is distinct from a frozen dependency replay.
The follow-up should capture the actual verifier dependency graph without changing
emitter/captured source, tool installation, trust or quota controls.

Exact follow-up: Sarasvati **#1816**, capture actual Prusti formal dependencies
and check offline fresh-target identity/negation replay in a new worktree.
Draft review: https://github.com/sahastasai/psync/pull/119; no merge/deploy.
