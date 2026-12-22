# Sarasvati1833: guarded archived dependency replay

## Hear it as it is

“Make archived dependency replay reusable with guarded fresh outputs.”
Baseline is commit995e72fd0f385e673babc114c7200571066c1be3, accepted diagnostic1816:
manual setup in pin-r1/final-check.sh uses fixed /tmp paths and needed a separate
resume after a driver-path spelling error. Existing receipts report15 compiled
versions and offline identity0/intended semantic-negation101. These are baseline
reported results, not rerun by1833 yet.

## Reflect

**Construal:** an archive is not a portable verifier. Admission requires the exact
archive plus the installed local tool and path-source identities; a fresh output
must be reserved atomically. Package-set equality and exact diagnostics must be
checked after replay. Hash snapshots do not exclude concurrent changes. A Rust
host-tool test is not a Prusti or Lean proof. Preserve existing checker/trust gates.

## Plan and acceptance

Implement a Rust orchestrator around unchanged graph1816/rustc1816; guard archive,
local source/tool hashes and fresh output before invoking capture through trs.
Check intended0/101 diagnostics and15 observed versions, then independent refusal
and preservation controls. Record effort without numerical time-saving claims.

Private issue: https://github.com/sahastasai/sarasvati-action-items/issues/116.
GitHub reports psync public; no private claim details posted there by this pass.

## Blockers

No implementation blocker. Governed reviewer chooser will be attempted with the
existing quota rule; a refusal does not count as an independent review.

## Verification

Pending. Host tool Prusti and Lean proofs are missing. No new trust is declared.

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
