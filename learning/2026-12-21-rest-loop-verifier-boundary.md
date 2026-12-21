# A semantic control must reach the semantic checker

## See it how it is

**Construal:** #1790 must distinguish “the changed loop violates its contract”
from “Prusti cannot encode either loop.” Earlier #1737 evidence already exposed
a mutable-Vec permission failure. Adding a negated contract alone would not
make a repeated encoding failure a vacuity result.

**Tested:** the new Rust materializer preserves the captured runtime and checks
the loop's byte identity, then adds three closed semantic contracts observing
status and retained state. It creates a contract negation and an append-zero
body mutant. Native and formal controls use separate target directories.
Current evidence: [#1790](../docs/evidence/1790/README.md).

## See it better than it is

Ask “which phase rejected this input?” before calling a negative control killed.
Compile each control, establish positive execution, and keep native assertion
failures separate from formal postcondition failures or encoder errors. A small
closed input is an applicability probe, not an induction hypothesis.

## Make it how you see it

Completed: source-bound fixture materialization and identity checks; native
positive3/3 pass and negation/mutant each3/3 fail after compiling. Prusti rejects
all fixtures before semantic verification: impure Vec indexing in specifications
and unsupported MaybeUninit union in the Vec constructor. **Missed:** native
validity was taken as a reason to try an unsupported pure observation. Ask about
specification and setup encoding before ascribing their failure to the loop.
Open under sarasvati #1790: isolate the same block with supplied Vec arguments
and a length-only postcondition, then record exact phase-specific diagnostics.
The probe never establishes whole-loop source refinement or production emitter
correctness.
