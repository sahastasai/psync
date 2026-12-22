# Sarasvati1833: guarded archived dependency replay

## Hear it as it is

“Make archived dependency replay reusable with guarded fresh outputs.”
Baseline is commit995e72fd0f385e673babc114c7200571066c1be3, accepted diagnostic1816:
manual setup in pin-r1/final-check.sh uses fixed /tmp paths and needed a separate
resume after a driver-path spelling error. Existing receipts report15 compiled
versions and offline identity0/intended semantic-negation101. These are baseline
reported results, not rerun by1833 yet.

## Reflect

**Construal:** an archive is not a portable verifier. Admission requires the exact
archive plus the installed local tool and path-source identities; a fresh output
must be reserved atomically. Package-set equality and exact diagnostics must be
checked after replay. Hash snapshots do not exclude concurrent changes. A Rust
host-tool test is not a Prusti or Lean proof. Preserve existing checker/trust gates.

## Plan and acceptance

Implement a Rust orchestrator around unchanged graph1816/rustc1816; guard archive,
local source/tool hashes and fresh output before invoking capture through trs.
Check intended0/101 diagnostics and15 observed versions, then independent refusal
and preservation controls. Record effort without numerical time-saving claims.

Private issue: https://github.com/sahastasai/sarasvati-action-items/issues/116.
GitHub reports psync public; no private claim details posted there by this pass.

## Blockers

No implementation blocker. Governed reviewer chooser will be attempted with the
existing quota rule; a refusal does not count as an independent review.

## Verification

Pending. Host tool Prusti and Lean proofs are missing. No new trust is declared.
