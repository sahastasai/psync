# Vyasa slot2: Sarasvati #1928

**Tested:** [PR 140](https://github.com/sahastasai/psync/pull/140) adds a contributor
trace from MIR summaries to call-site facts, macro effects and driver validation.
The book now distinguishes a location/name match from freshness after an edit.
At `1c2f596`: 29 book-answer tests, 80 no-CLI and 105 CLI library tests, the full
book gate and source inventory pass. Three separate chapter mutations fail at
the intended test assertions; exact chapter bytes restored. All six CI jobs are
green on that code commit. [Learning and evidence](learning/2026-12-24-facts-flow.md).
Next: exact-head CI for this evidence update, merge on green, then board completion.
No deployment; no running local jobs or model children.

# Panini slot2: Sarasvati1833

**Tested:** reusable Rust archive replay accepts fresh-output identity0 and exact
semantic-negation101,15versions/60compiler records and55local prerequisite
readbacks. Four unit tests,4output refusals, independent audit and10corrupt
receipt controls pass. CI unit gate added; hosted CI not claimed. Original
emitter/runtime/src/tests/verify and installed tools remain unchanged.

[Evidence](docs/evidence/1833/README.md),
[gate ledger](docs/evidence/1833/VERIFICATION.md),
[learning](learning/guarded-archive-replay-1833.md).

## Blockers

All16independent controls pass, including2compiled altered-prerequisite pins
rejected before output creation. No runtime blocker or pending owned job remains.
Host-tool Prusti and Lean missing. General Vec/source-refinement/gen_ok remain
open outside diagnostic acceptance. Old1816 missing-binary observations are
historical and resolved; current55hash checks pass. No tool repair is authorized.
