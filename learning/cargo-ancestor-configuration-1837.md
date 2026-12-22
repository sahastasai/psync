# An isolated Cargo home does not isolate Cargo configuration

## See it how it is

**Tested:** the #1837 review of `replay1833.rs` found that Cargo merges an
ancestor `.cargo/config.toml` even with a fresh `CARGO_HOME`. A real Cargo
counterexample compiles with the ancestor file removed and fails at its planted
`compile_error!` with the file present. The Rust replay now refuses both Cargo
config names in output/work ancestors, including dangling links. Five admission
tests and a saved full diagnostic replay pass. See the [review evidence](../docs/evidence/1837/README.md).

**Construal:** a fresh home was being taken for all configuration. The proper
question is which configuration layers the actual child process reads.

## See it better than it is

**Construal:** test each boundary separately: Cargo's ancestor lookup, the
scheduler's inherited and explicit environment, and the compiler receipt's
sampled identities. Rejecting one configuration source does not prove hermetic
execution. Separately written audit code is not an independent-agent verdict.

**Missed:** the continuation's first build assumed `/bin/bash` existed. It
returned 127 without compiling; the retained rerun uses the installed shell.
Check executable paths before job submission.

## Make it how you see it

**Completed/tested:** ancestor refusal correction, five unit tests, separate
audit, ten corrupted-receipt rejections and four fresh-output refusal controls.
**Open in #1837 at this checkpoint:** finish the independent real-Cargo
inherited/explicit flag controls, then record a bounded verdict on the same
review branch. Host-tool Prusti and Lean proofs remain missing; check-then-run
races and sampled rather than loaded-process identities remain accepted limits
of diagnostic infrastructure. No permission or proof standard changes follow.
