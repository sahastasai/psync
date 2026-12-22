# Capture the evidence at the boundary where it exists

## See it how it is

**Tested:** Sarasvati1816's Rust Cargo proxy captured actual feature arguments,
manifest/lock snapshots and a successful identity verifier run. The locks had
three packages while15packages appeared in compile/check output. Feature-enabled
metadata had28packages and returned identical output offline with --locked,
without making the saved lock complete. Source graph equality, compiled-package
observations and pinned dependency reproduction are different claims.

**Tested:** the installed canonical binary became unavailable after the run, so
its actual loaded identity was not captured. Source Git identity cannot fill
that hole. Exact receipts and independent comparisons are in
../docs/evidence/1816/README.md; no pinned verifier replay is accepted.

## See it better than it is

**Construal:** identify when each claimed fact becomes observable before choosing
the capture boundary. Capture executable hashes before a long job; collect
compiler arguments/resolved inputs while they exist, then check identities again.
An accurate missing-evidence result is more useful than a reproducibility claim
built from a final lock alone.

## Make it how you see it

**Completed/tested:** Rust process capture and refusal checks; actual identity
receipt; feature metadata replay; all15observed package versions matched;
unchanged sources/process manifests; documented missing tool-binary identity.

**Open:** Sarasvati1816 / GitHub123: add compiler process capture and, once the
canonical tool is available, run fresh offline identity plus intended negation.
No installed tool, trust or quota change is authorized by this continuation.
Lean is missing; no Rust+Lean verification or time-saving measurement is claimed.
