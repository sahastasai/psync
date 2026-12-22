# Scoped review decision: guarded archived diagnostic replay

**Request:** review `replay1833.rs` and `audit1833.rs` at
`c649d52e4c97c096f3f37da8ca6c2500da3241c2`; challenge fresh-output reservation,
prerequisites, Cargo configuration and process status/provenance.

**Construal/reflection:** a fresh Cargo home is not all Cargo configuration;
an inherited caller variable is not necessarily a transported child variable;
sampled file identity is not loaded-process attestation. Each needs its own
checkable observation. The scope is reproducible diagnostics, not a verified
filesystem/process theorem.

**Tested verdict:** one concrete Cargo ancestor-configuration finding is
corrected by the Rust refusal guard. The saved full replay after that correction
returns identity0/intended-negation101, 15 package versions and 60 compiler
receipts. The current continuation independently reruns the separate receipt
audit, five unit tests, ten corrupted-receipt controls and four output refusals.
The proposed inherited-RUSTFLAGS defect is not reproduced: real-Cargo
clean/inherited/explicit controls return 0/0/101 with the explicit case failing
at its planted error. See [README.md](README.md) for exact commands and logs.

| boundary | evidence and scope |
| --- | --- |
| Fresh output | Unit tests and separate binary controls reject existing and dangling outputs; preserve sentinel and create no fresh output on refusal. `create_dir` reserves the admitted output atomically. |
| Archive/local prerequisites | Fixed archive digest and 55 local readbacks agree in the accepted replay/audit. Prior #1833 compiled altered tool/source-pin controls refused before output creation. The current wrong-archive refusal passes. |
| Cargo configuration | Real ancestor-config counterexample, new refusal test and saved positive replay. Both config names and dangling entries refuse. Current inherited/explicit flag transport is exercised separately. |
| Process status/provenance | Unit test distinguishes compiler1 from Cargo101; audit ties expected compiler digest/path to argv and checks exact diagnostic location. Ten receipt corruptions reject, including compiler status, digest, package version, fixture and offline/overflow context. |

**Limits:** this is Panini's single-agent review. The governed automatic chooser
reports no schedule, so no independent-agent verdict is claimed. The separately
implemented audit is independent code, not another reviewer. Rust host-tool
Prusti: **missing**; Lean: **missing**. Identity-fixture Prusti pass and intended
negation failure are diagnostic controls, not proofs of the orchestrator.
Check-then-run races, ambient host prerequisites and incomplete process-image
attestation remain explicit limits. Absence of ancestor config at review time
does not prove its historical absence. No general Vec/refinement theorem,
hermetic verifier image or measured speedup follows.

**Integration remains open:** stacked draft psync PR132 depends on PR130 and the
parent train. Hosted CI has not run on this stacked branch; no exact-head green
CI or merge authorization is inferred from local checks. Private issue116 stays
open for integration. No tool repair, quota/startup/trust/permission change,
merge, production action or client message is part of this review.
