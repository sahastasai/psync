# #1808 verification ledger

| Component | Status | Evidence and limit |
| --- | --- | --- |
| Untouched borrowed Vec length frame | Prusti pass | boundary-r1 identity0, no preconditions, overflow ON |
| Identity negation | Intended rejection | Assertion101; no internal/invalid-specification error |
| One borrowed push length frame | Prusti fail | Postcondition101, no loop/call/Result present |
| Push with scalar overflow bound | Prusti fail | Postcondition101; bound alone does not suffice |
| Push local snapshot | Prusti fail | Assertion101; does not depend on postcondition old syntax |
| Capacity premise | Unsupported specification | Impure Vec::capacity; contracts skipped |
| Actual reset state mutation | Intended rejection | Postcondition101 and native nonempty length decrease; no positive push accepted |
| Native cases | Tested | 9 per nonmutant fixture, isolated targets |
| Rust materializer | Native tooling | Not Prusti-verified |
| Lean / emitted-source refinement | Missing | No Lean addition or Rust/Lean source correspondence |
| Independent model review | Unavailable | Governed timeout124 after150s, no verdict |
| Runtime / emitter / captured replay | Unchanged | Parent4f54baa source comparison |

All results are diagnostic observations, not full Rust+Lean verification. Logs,
sources, lockfiles, exact exit codes, and trs receipts are retained by run.
