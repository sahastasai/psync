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

## Follow-up, 2026-12-22 ~11:20Z (compiler boundary)

**Tested:** a Cargo `RUSTC_WRAPPER` recorded every compiler process: exact argv
bytes and spawn-time hashes of the compiler and its `--extern` inputs. A
regression check found two deliberate mutants. A native run with the formal
feature matched all 14 formal dependency package versions. Offline runs failed
in two different ways (an evicted archive, then a re-resolution to uuid 1.28.0
and a yanked crate). That shows the feature graph is re-resolved per run, not
pinned by the 3-package lock.
**Better:** decide the pinning artefact (full-graph lock or vendor) before the
first formal run, and hash binaries at the process boundary when they run.
**Missed:** the compare script counted path-less `--extern proc_macro`.
Independent checks also need their own small fixture before they meet real data.
**Open:** a Prusti run through this wrapper and the offline identity/negation
replay, both held by the missing canonical binary.

## Follow-up, 2026-12-22 ~11:49Z

**Tested:** after the canonical launcher became available, the same compiler
wrapper captured32 invocations in an identity0 formal run. Its15 package versions
match both Cargo's lines and capture-r1 exactly. The current missing-binary
blocker is resolved; old missing-binary observations remain historical.
**Better (construal):** recheck availability at the start of the next bounded
pass, then act on the new result rather than repeat recovery triage.
**Open:** exact-graph source pin and offline identity/negation. Compiler wrapper
hashes prusti-rustc, not its driver child. No prior loaded identity is inferred.

## Follow-up, 2026-12-22 ~12:02Z (pin before resolution)

**Tested:** exact24-package registry vendor set in an isolated Cargo home
replays identity0 and intended-negation101 offline on fresh targets. All15
compiled versions match the original formal run; native14versions also match.
**Better (construal):** a source replacement constrains the resolver's available
inputs even when the final lock omits feature-enabled packages. A repeated
package list alone does not constrain them.
**Open:** restored-archive replay, integrity refusal controls and child-driver
identity; no general Vec contract, Lean or source refinement follows.

## Current outcome, 2026-12-22 ~12:25Z

**See it how it is (tested):** the saved2.2MiB registry snapshot restored at a new
path also gives offline fresh-target identity0/semantic-negation101. All15compiled
versions agree with the original capture. Missing uuid and changed cfg-if source
are rejected; existing output refuses without changing it. Executed-driver trace,
5tool and50local-source before/after hashes delimit the observed identity.
The first trace audit failed at symlink spelling; the corrected comparison
resolves the expected path and the retained result audit passes.

**See it better than it is (construal):** bind each claim to the boundary that
can support it: source restriction for resolution, compiler records for inputs,
execve for path, before/after hashes for sampled identity, exact assertion for
semantic rejection. A lock, a path, an exit code and a proof are different things.

**Make it how you see it:** diagnostic obligations and restore/integrity controls
are complete in1816 evidence. Keep the3path packages and tool hashes as explicit
local prerequisites; the registry archive is not a complete portable verifier.
General Vec contracts, Rust-tool Prusti proofs, Lean and source refinement remain
outside this diagnostic acceptance. No runtime, installed tool, trust or owner
permission changed, and no measured future time saving is claimed.
