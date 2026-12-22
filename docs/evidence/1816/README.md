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
