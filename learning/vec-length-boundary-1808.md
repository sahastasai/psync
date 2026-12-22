# A composite length failure does not identify its first boundary

## See it how it is

**Tested:** #1806's full replay length invariant failed. In #1808, a single
borrowed `Vec::push` already fails the monotonic length postcondition without
any loop, replay runtime call, or early Result return. An untouched borrowed
Vec passes the same postcondition and rejects its negation. Replacing `old`
with an explicit entry snapshot still fails after push. This localizes a
measured failure without claiming its internal cause or a runtime defect.

My first capacity premise assumed `Vec::capacity()` was usable in specifications.
**Tested:** this installation rejects it as impure, skipping the contracts. A
raw verification error elsewhere in that fixture is not a valid proof control.
The earlier offline run stopped at yanked dependency resolution; the checking
receipt prevented counting that compiler failure as evidence about Vec.

## See it better than it is

**Construal:** ask “what is the earliest operation whose relation is not
retained?” before adding invariants to a larger generated loop. Check an identity,
one operation, explicit snapshots, and the actual diagnostic category. A failing
negative control cannot validate a positive that never passed. A native mutant
should fail on the property under investigation: here a nonempty Vec's length
actually decreases, before a broader element-equality assertion is reached.

## Make it how you see it

**Completed/tested:** retained diagnostic sources and receipts; added a Rust
materializer with separate targets, overflow ON, exact-obligation acceptance
checks, immutable run names, identity negation, and native state witnesses.
Evidence and precise statuses: `docs/evidence/1808/README.md` and `VERIFICATION.md`.

**Completed/tested:** Sarasvati #1808 exact-diagnostic replay and independent
source/receipt/refusal audits. The loop/runtime/Result ladder has no supported
standalone push premise yet. This smallest retained failure closes a diagnostic,
not the generated replay proof. Do not add a trusted Vec replacement or claim the
generated replay verified. Lean remains missing. No time saving or verifier
soundness claim follows.

**Next:** Sarasvati **#1813** records the owned-vs-borrowed single-push call-model
comparison after #1808, requiring a new worktree and exact board claim. A value-returning Vec fixture
and local snapshots can distinguish another call-model limit from a borrower-only
failure; the actual installed call contract must be inspected before naming cause.
The final lockfiles also omit formal-only dependencies: do not call them a fully
pinned replay environment merely because the sources and receipts are retained.

**Reflection (construal):** an annotation's familiar name is not evidence that
its callee is pure; a downstream failure is not its own causal explanation.
