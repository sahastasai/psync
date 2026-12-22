# Keep runtime/model identity distinct

## See it how it is

**Tested by source inspection:** LoopPoll described a `retain_mut` runtime sweep;
current `advance` scans reusable physical slots. A reused storage index is not its
input/result index. **Construal:** the models can still fit the runtime through an
order-insensitive relation, but that relation is not supplied by the existing
ordered `pass` theorem. Added a correspondence map and a fail-closed byte-drift
contract with runtime-index and model-count mutants, without changing proof bodies
or production Rust. Sarasvati #1584 tracks evidence and remaining work.

## See it better than it is

Ask which identity and which order each variable denotes before calling a hand
model a refinement of current code. Hash equality protects freshness only.

## Make it how you see it

Completed: corrected model headers, documented exclusions and a concrete reuse
trace, and added an automatic cargo-test drift contract. Pending: run the gate and
record its receipt on #1584. Next proof obligation: relate a reusable-slot runtime
state to LoopSlots with distinct carried result indices and arbitrary physical
scan order. Accepted limit: no extracted semantics or verified harness claim.
