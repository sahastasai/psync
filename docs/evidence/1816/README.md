# Sarasvati #1816: actual formal dependency capture

## Current result, 2026-12-22 ~12:25Z

**Tested diagnostic acceptance:** actual compiler process capture and an exact
registry source snapshot reproduce the captured formal dependency versions on
fresh offline targets. Both the initial vendor set and its saved archive restored
at another path give identity0 and semantic-negation101 at the intended assertion,
with overflow ON and no internal/invalid-specification/postcondition error.
Each offline pair records60compiler processes and15distinct package versions,
equal to Cargo's compile/check lines and capture-r1. Native-r5 reaches the same
14dependencies, then fails at the documented plain-rustc/Prusti feature boundary.

`pin-r1/vendor.tar.zst` contains exactly24registry source packages (2.2MiB archive;
18MiB unpacked), including target-specific dependencies from the28-node metadata
graph. `pin1816.rs` makes an exact-version resolver and calls Cargo vendor. The
three local Prusti path packages remain installed dependencies: their50source
file hashes are checked before/after the restored replay. This is a registry
snapshot with measured local tool/source identities, not a relocatable Prusti
installation. The final fixture lock still has3packages; it is **not** the pin.

**Tested independent controls:** package directory set equals the24expected
name/version rows; removing uuid rejects offline resolution with101; changing
cfg-if source rejects its checksum with101; existing output refuses with101
without changing the prior manifest/lock. See `pin-r1/resume-check.log` and the
retained stderr/exit receipts. The restored formal run's initial audit stopped
at a wrong driver path spelling; `MISSED.md` records that failure and correction.
No failed gate is represented as a successful job.

**Tested tool identity boundary:** `pin-r1/execve.txt` records the resolved
prusti-driver path actually executed. All5before/after executable hashes agree,
including driver; per-compiler spawn-time hashes identify prusti-rustc and extern
inputs. These observations do not prove absence of changes between snapshots,
identify capture-r1's old loaded binary, or attest to all JVM/backend files.

**Measured:** restored formal job j261222121747867-3289531-0 used0.65GiB peak,
92CPU-s; its exit1 was the path-audit failure after both formal expectations passed.
Resume j261222122315089-3352148-0 exited0. Rounded zero counters on that short
resume are not interpreted as zero resource use. Earlier jobs are listed below.

**Limits:** diagnostic acceptance only. Prusti fixture identity passes and its
semantic negation fails as intended; the Rust diagnostic tools themselves have
no Prusti proof. Lean missing; no general Vec contract, Rust/Lean source
refinement, installed-tool repair, trust change, merge or production release.
Governed reviewer chooser refused (no schedule); no independent-agent verdict.
Sections below retain the chronological observations and earlier open steps.

### Reproduce with a new output tag and fresh scratch

Restore `pin-r1/vendor.tar.zst` into a fresh directory. Set a fresh CARGO_HOME's
config.toml to replace crates-io with that absolute vendor directory; the saved
vendor.stdout shows the config shape, but its original /tmp path must be changed.
Require the local path-source and tool hashes to match before claiming this
candidate's reproduction. Compile graph1816.rs and rustc1816.rs with the recorded
nightly, set RUSTC_WRAPPER and a fresh RUSTC1816_DIR, then run graph1816 `offline
NEW_TAG` through trs with SCRATCH_ROOT fresh, CARGO_NET_OFFLINE=true and
GRAPH_SEED_LOCK pointing to capture-r2/identity/Cargo.lock. Inspect the two exact
diagnostics and compare all recorded packages, rather than treating exit0 of a
wrapper as acceptance. `pin-r1/final-check.sh` records the complete exercised
procedure with its resolved-path correction; `resume-check.sh` checks the retained
restored run and integrity controls without repeating the formal work.

## Hear it as it is

Capture the actual Prusti formal dependency graph and test fresh-target offline
identity plus intended semantic negation. Parent is
04f56b6719b836796cca8f91bf55d13cd5c14bb6; no emitter, runtime, captured source,
installed binary, library trust or overflow policy change is authorized.

## Reflect

**Tested source inspection:** the installed launcher source at
`prusti-launch/src/bin/cargo-prusti.rs:57` enables
`prusti-contracts/prusti` for its check invocation. Feature detection calls
`cargo tree` without that feature (`prusti-utils/src/launch/mod.rs:428`). The
proc-macro manifest makes `prusti-specs` and `proc-macro2` optional behind that
feature. This is a concrete graph-selection difference, not evidence of a
transient manifest edit. No manifest edit was found in those launch paths.

**Tested baseline:** #1813's final formal lock contains three packages and
omits libc/getrandom compiled in its formal logs. Installed tool repository
HEAD is 682edd0677366365f2ea07c1c20cd11c5762dcab (untracked target reported).
Source identity alone does not identify a loaded binary; binary hashes and
actual intercepted Cargo commands remain to be captured.

**Construal:** capture at the supported `PRUSTI_CARGO_PATH` process boundary,
then compare feature-enabled metadata, lock bytes, source/tool hashes and
fresh-target verifier outcomes. A final lock or a cargo tree alone is not a
record of the exact compiler invocation. No pinned replay is claimed yet.

## Initial blockers and next action (historical)

No owner blocker. Implement bounded Rust diagnostic capture; run through trs
with existing CPU/memory limits. Acceptance requires identity0, intended
negation101 at its assertion, no invalid/internal specification error,
matching feature graph and offline fresh targets. Lean is missing; diagnostic
acceptance is not a Rust+Lean verified deliverable.

## Results of this bounded pass

**Tested:** `graph1816.rs` uses supported `PRUSTI_CARGO_PATH` to record the real
`tree` and `check --features prusti-contracts/prusti` calls. It retains only
selected environment fields, complete argument vectors, exit codes, and manifest
and lock bytes before/after each command. Capture-r1 identity passes Prusti with
overflow ON and no assertion, postcondition, invalid-specification or internal
error. All manifest snapshots agree with the fixture. The check's before and
after locks still contain three packages; this interception boundary alone does
not capture a complete lock graph. No temporary-manifest lifecycle was observed.

**Measured:** trs `j261222100123500-2082616-0` exited0, peak0.56GiB and32CPU-s;
requested2GiB/2CPUs. These measurements describe this one capture.

**Tested:** source-feature `cargo metadata --features prusti-contracts/prusti
--format-version 1` returns28packages and28resolve nodes. An offline `--locked`
query returns byte-identical JSON; the before/after lock bytes also agree, but
still contain only three packages. All15package name/version pairs reported as
Compiling/Checking in capture-r1 occur in that metadata. This is a source graph
with features, including target-specific packages; it is not a claim that all28
packages were compiled. Registry sources and manifest paths are in packages.tsv;
feature selections and dependency edges are in resolve.json. No assertion is
made that an unrecorded prior loaded binary was built from this source tree.

**Measured:** metadata job `j261222102957346-2318850-0` exited0. Its rounded
resource counters were zero and are not interpreted as zero resource use.

**Tested boundary:** after the successful capture, the canonical wrapper's
`--version` exits127: `target/release/cargo-prusti` is missing. The `target`
symlink, failure diagnostic, source/wrapper hashes and nightly Cargo/rustc
versions are retained in tool-boundary/. No cause or responsible worker is
inferred. No alternate binary was substituted or installed. The binary loaded
for capture-r1 was not hashed before becoming unavailable. Consequently this
pass does not establish tool-binary identity or pinned verifier reproduction.

**Tested independent checks:** the separately written audit compares online and
offline metadata, all15observed compile/check package versions, fixture sources,
manifest snapshots, feature arguments and overflow environment. Unsafe and
already-existing output names each refuse with101 before creating scratch;
the earlier summary remains byte-identical. Rust warning-free compilation,
rustfmt and unchanged original src/tests/verify checks pass. The authored audit
procedure is preserved as independent-audit.txt (shell verification procedure,
not an additional implementation language). See independent-audit.log.

**Limit:** no reviewer verdict was obtained. The governed automatic subagent
chooser refused with `sarasvati: the rule has no [schedule]` (exit3); no raw
model client, quota edit or new provider selection was used to bypass it.
Artifact comparisons above were written independently of the capture code;
they are not an independent-agent review or a formal proof.

## Earlier continuation (superseded by current result)

Activity1816 remains partial. Its offline verifier replay step is held by the
missing canonical binary. Other work in scope remains: add a Rust compiler
process-boundary capture to observe dependency identities before driver startup,
while preserving exact arguments/status, then run it when the canonical tool is
available. Do not repeat the owned/borrowed Vec framing investigation. Do not
claim that a three-package lock or repeatable metadata pins the verifier graph.

To reproduce the already-executed capture when the canonical tool is available,
compile scripts/charon/replay_emitted/graph1816.rs and submit under trs:

```sh
trs run --name panini1816-capture --class interactive --mem 2G --cpus 2 --timeout 20 \
  --dir "$PWD" --env SCRATCH_ROOT=/tmp/panini1816-NEW \
  -- /absolute/path/to/graph1816 capture NEW
```

Use fresh tag/scratch names. The implemented `offline TAG` mode requires
GRAPH_SEED_LOCK and fresh targets; it has not been accepted or exercised in this
pass and must not be represented as a working pinned replay. The next test must
include identity0 and semantic negation101 at the intended assertion, with
source/tool/dependency identities and no unrelated diagnostic.

**Prusti:** captured identity pass; offline identity/negation unrun.
**Lean: missing.** This diagnostic tooling is tested, not a Rust+Lean verified
deliverable. No original emitter/runtime/captured source, installed tool, trust,
quota, startup, approval, merge, deployment or outbound-message change occurred.
Exact board issue: https://github.com/sahastasai/psync/issues/123.

## Compiler process boundary (pass 2026-12-22 ~11:20Z)

**Tested source fact:** cargo-prusti sets `RUSTC=prusti-rustc` and does not
clear `RUSTC_WRAPPER` (`prusti-launch/src/bin/cargo-prusti.rs:95`). Cargo runs
`$RUSTC_WRAPPER $RUSTC args…` for every compiler process. That is a supported
boundary that sees each prusti-rustc process before it starts.

**Tested tool:** `scripts/charon/replay_emitted/rustc1816.rs` records, per
compiler process: exact argv bytes (`argv.bin`, NUL-separated), cwd, the
`CARGO_PKG_*` env, and sha256 of the compiler and of every `--extern` path,
taken before spawn. It then runs the compiler with the same arguments and
inherited stdio, and exits with its code (128+signal on a signal).
`rustc1816-check.sh` was written apart from the tool. It checks argv bytes
(space, empty, newline, 0xff, all three `--extern` forms), stdio, exits
0/1/101/7/SIGTERM, the hashes, PATH resolution, and refusal without a capture
dir. `compiler-boundary/audit.sh` passes: rustfmt, -D warnings, check. The
mutants drop-first-arg and exit-zero are each rejected (audit.log).

**Tested native run, not Prusti** (canonical binary still 127 at 11:02Z):
`compiler-boundary/native-run.sh`, nightly-2026-08-15, the capture-r1 identity
fixture, `--features prusti-contracts/prusti`, wrapper sha256 ae286cd7…
(`wrapper.sha256`).
- native-r1, offline: fails. Cargo re-resolves ("Locking 2 packages") and
  `cfg-if v1.0.5` is not in the local registry cache. 7 rustc probe records,
  all exit 0.
- native-r2, `cargo fetch` (exit 0) then offline check: fails. The offline
  feature resolution picks uuid 1.28.0, not formal's 1.29.3, and stops at
  yanked pin-project-lite 0.2.17. The lock after fetch still holds 3 packages.
- native-r3, online: resolves; build scripts fail because `cc` is not on the
  job PATH.
- native-r4, online, `cc` on PATH: 32 compiler records (31 exit 0, 1 exit 1),
  one rustc hash (2080c4d7…) for all of them, 50 spawn-time input hashes.
  `compare.sh` passes. The 14 recorded (CARGO_PKG_NAME, VERSION) pairs equal
  Cargo's Compiling/Checking lines byte for byte. They equal formal
  capture-r1's list in name and version, except the fixture crate, which is not
  reached: prusti-contracts with the `prusti` feature does not compile under
  plain rustc (272 errors), as expected without the Prusti driver.
- `compare.sh` first counted `--extern proc_macro` (no path) as a hashable
  input. The wrapper was right; the counter was fixed and rerun.

**What this establishes:** the feature-gated dependency graph is chosen again
at each verification from the registry index and local cache. The 3-package
lock does not fix it. Offline replay therefore needs a lock that holds the
full feature graph, or a vendored source set, made before the run. A final
lock alone cannot be replayed (r2 tested this). This rustc boundary records
the inputs actually passed to each compiler process.

**Measured:** trs native-r4 `j261222111724038-2750941-0`: peak 0.49 GiB,
13 CPU-s. r1–r3: `j261222110735680-2674120-0`, `j261222111556240-2742961-0`,
`j261222111651245-2747819-0`, all trs-exit 0 with Cargo exit 101 recorded.

**Still open:** a Prusti run with `RUSTC_WRAPPER=rustc1816` (that hashes
prusti-rustc; prusti-driver is a further child process, not hashed by this
boundary); a pinned full-graph lock or vendor set; offline fresh-target
identity 0 + negation 101. All need the canonical binary. Lean: missing.
Nothing in installed tools, trust, quota or startup was changed.

## Formal compiler boundary, 2026-12-22 ~11:49Z

**Tested:** canonical launcher became available again without this lane repairing
or replacing it. `capture-r2/summary.tsv`: identity0, no assertion/postcondition,
internal or invalid-spec diagnostic; overflow ON. `compiler-boundary/formal-r2`
contains32 compiler-process records. Independent `compare.sh formal-r2` passes:
15 recorded package versions = Cargo lines = original formal capture-r1 set.
Spawn-time hashes now identify actual prusti-rustc inputs, not only source HEAD;
launcher and prusti-rustc hashes taken before capture are in launcher.sha256.
The driver child remains outside this wrapper boundary. This does not retroactively
identify the loaded binary of capture-r1.

**Measured:** trs j261222114830192-3009222-0 terminal0, peak0.54GiB,30CPU-s.
**Open:** pinned offline identity and intended negation; Lean missing. Governed
review chooser again refused because rule has no [schedule]; no agent verdict.

## Exact registry snapshot and first offline replay, ~12:02Z

**Tested:** Rust pin1816 prepared a resolver with all24registry packages from
metadata-r1 at exact versions; Cargo vendor produced exactly those24directories.
Isolated CARGO_HOME has only a source replacement pointing to that vendor set.
No shared Cargo configuration was changed. `offline-r1/summary.tsv` records
identity0 and intended semantic-negation101/assertion, both without unrelated
Prusti diagnostics and with overflow ON, --offline and --locked, fresh targets.
The compiler boundary has60records and15package versions, exactly equal to
Cargo's lines and formal capture-r1 (`compiler-boundary/offline-r1/compare.log`).

**Tested:** fresh native-r5 with the same isolated offline source set records
14dependencies at the same versions, then101 at the previously observed
plain-rustc/prusti feature boundary; this is not a native success claim.
**Measured:** offline formal job j261222120128669-3150025-0 peak0.65GiB62CPU-s;
native j261222120402768-3166691-0 peak0.31GiB13CPU-s; both expectation jobs0.
**Open:** snapshot archival/restoration and missing/altered-source rejection
controls; actual child driver trace and before/after path-source identities.
