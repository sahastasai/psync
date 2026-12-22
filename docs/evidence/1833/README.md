# Sarasvati1833: guarded archived dependency replay

## Current result: tested diagnostic acceptance

The reusable Rust command restores1816's archived source set into a caller-selected
fresh output, configures an isolated Cargo home and runs the unchanged graph and
compiler capture through trs. Its fresh replay in a path containing spaces is
accepted: identity0, intended semantic-negation101 at src/lib.rs:9:20,
15compiler-observed package versions equal to baseline,60compiler records and
55local prerequisite readbacks agree. Exact receipts: [replay-r2](replay-r2/).
The24registry-package archive is unchanged; no tool installation is packaged.

**Tested:** warning-free compilation;4unit tests including the compiler1/Cargo101
regression; independent existing-output, dangling-link, wrong-archive and relative
output refusals; separate receipt audit and10corrupted-receipt rejections. CI now
runs the4unit tests without requiring the installed verifier. Source-census and
CI-quote doc checks pass. Logs: build-check-r3.log and independent-r5.log.

**Tested:** both compiled altered-prerequisite-pin controls reject before output
creation: wrong installed-tool hash and wrong local-source hash. The installed
files remain unchanged. The unit test also changes/removes a real private file
and rejects it. These add2controls to the4output refusals and10receipt mutants.
Raw generated mutant sources, compile receipts and refusals are preserved in
[prerequisite-mutants](prerequisite-mutants/); no installed source was edited.

**Measured:** accepted replay elapsed88.064seconds including its two compilation
jobs, formal capture and admission waits. Formal child
j261222135141688-4056260-0 used0.64GiB peak and74CPU-seconds, terminal0. The job
requested2GiB/2CPUs; trs reported0.9GiB assigned at its dynamic readback. Full
receipts are saved. No matched manual baseline timing exists, so no numerical
future-time saving is claimed. Pass wall time includes substantial shared-host
queueing; waiting is not completed work.

## Hear it as it is

“Make archived dependency replay reusable with guarded fresh outputs.”
The authoritative baseline is995e72fd0f385e673babc114c7200571066c1be3. The accepted
manual1816 procedure used fixed/tmp paths and required a resumed driver-path
audit. Reuse that exact archive/source/diagnostic boundary; preserve installed
tools, checker trust, overflow, original source and quota/startup policy.

Private code issue and exact worker claim:
https://github.com/sahastasai/sarasvati-action-items/issues/116.
GitHub reports psync public, so the required private claim uses the board's
verified private action-items repository. No claim token is published here.

## Reflect

**Construal:** an archive is not a complete portable verifier. The admission
boundary is an exact archive plus installed prerequisites and atomically reserved
fresh output. A process exit is interpreted at its own boundary: compiler1 is
Cargo101 for the intended negation. Cargo tree and check differ in CLI arguments;
both must remain offline in their captured environment. Plain-rustc probes and
Prusti-rustc invocations have different captured hashes.

**Tested:** the final orchestrator uses the exact fixed archive digest, checks
5tool/50local path-file hashes before output creation, reserves it with
create_dir, rejects existing outputs including dangling links, and never cleans
or reopens prior results. Sources, tools and Cargo config are staged inside its
own fresh output. A changed archive during copy or a failed later check retains
a partial output and returns failure. It never changes installed prerequisites.

The separately implemented audit checks raw fixture equality, exact diagnostics,
Cargo and compiler package sets, each compiler exit, hash-path/argv binding,
4offline/overflow contexts, one tree/check per fixture and --offline/--locked on
check. It is not an independent-agent review: the governed chooser reports no
schedule; no child or reviewer verdict was obtained. Unknown compiler hashes
are rejected. See [MISSED.md](MISSED.md) for all retained failed assumptions and
one failed edit transport. No failed job is represented as passing acceptance.

## Limits and open obligations

Host-tool **Prusti: missing; Lean: missing**. The existing identity fixture passes
Prusti and its false assertion fails as intended; that is not a proof of this
filesystem/process tool. See [VERIFICATION.md](VERIFICATION.md). No general Vec
contract, Rust/Lean refinement, gen_ok, new library trust or permission follows.

Hash comparisons are sampled identities. They do not prove absence of changes
between reads, attest to all JVM/backend/OS/toolchain files, or prove the bytes a
loaded process consumed. The command makes an isolated Cargo home; this is not
an attestation to all ambient host configuration or a hermetic verifier image.
Local path packages, the existing Nix rustup path, sha256sum, tar/zstd and trs
remain host prerequisites. Original emitter/runtime/src/tests/verify and both
captured diagnostic tools are unchanged. No merge, deploy or outbound client
message occurred.

## Command journey

The archive fixes the registry source snapshot. The installed Prusti files are
still explicit local prerequisites; this does not package a complete verifier.
The Rust command is dependency-free and uses the installed launcher’s recorded
nightly transport for its two unchanged diagnostic tools.

From the repository root, compile under the host's existing trs resource policy:

```sh
trs run --name panini1833-build --class interactive --mem 2G --cpus 2 --timeout 15 \
  --dir "$PWD" -- /nix/store/90ljbla2hjxx5w372fcwsl82i5pvn771-rustup-1.29.0/bin/rustup \
  run nightly-2026-08-15 rustc --edition=2024 -Dwarnings \
  scripts/charon/replay_emitted/replay1833.rs -o /tmp/replay1833-NEW
/tmp/replay1833-NEW /absolute/existing-parent/FRESH-OUTPUT \
  "$PWD/docs/evidence/1816/pin-r1/vendor.tar.zst"
```

The output's parent must already exist. UTF-8 paths with spaces are supported;
control characters, relative paths and traversal components are rejected.
The command checks the fixed archive digest and55local prerequisite hashes,
reserves output with create_dir, restores vendor/, creates its own Cargo home,
fixture layout, compiler recorder and fresh targets, then submits compilation
and capture sequentially through trs (2GiB,2CPUs,20minute job timeouts). Do not
wrap the orchestrator itself in a memory-reserving trs job: its children are
already admitted there. Waiting still consumes this pass's time budget.

Successful capture is accepted only after the exact Cargo0/101 diagnostics and
15compiler-observed versions match the baseline, exactly one compiler1 belongs
to the negation fixture, and55prerequisite readbacks agree. ACCEPTED.txt is a
diagnostic receipt; absence means the command did not accept the replay. The
command retains partial outputs. Retry using a different fresh path.

CI runs the helper unit tests without an installed verifier. Full replay and
independent controls require the named local prerequisites and resource gate.
No claim of CI success is made from local tests alone. See VERIFICATION.md for
missing host-tool proof gates and the sampled-identity limits.
