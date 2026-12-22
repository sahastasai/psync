# Sarasvati #1816: actual formal dependency capture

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

## Blockers and next action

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

## Exact continuation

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
