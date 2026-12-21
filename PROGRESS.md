# Panini slot2: sarasvati #1790

**Tested:** investigation complete by its explicit unsupported-boundary alternative.
Three native semantic cases pass; negated contracts and append-zero mutants
compile and each fail3/3. Prusti value contracts fail before semantics (impure
Vec indexing; constructor union). Supplied Vec arguments and length-only contract
remove those fixture errors: native3/3 pass, Prusti101 with
invariant.not.established:insufficient.permission on mutable Vec ownership.

[Receipts and scope](docs/evidence/1790/README.md),
[verification ledger](docs/evidence/1790/VERIFICATION.md).
No pending jobs. Production emitter/runtime unchanged. No formal rest-loop proof,
dual-gate verification, source refinement or gen_ok closure is claimed.

## Blockers

General rest-loop proof remains unsupported at the documented Vec ownership
boundary. This is not waiting for owner approval. Next useful research: minimize
the permission diagnostic, compare borrowed/owned carried state in diagnostic
fixtures, retain source provenance and full native cases. Earlier #1737 extraction
jobs are terminal historical evidence, not pending work.
