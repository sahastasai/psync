# Receiver contract isolation, #1737, December20UTC

**Result: partial; Prusti unavailable.** Runtime witnesses do not establish that
contract annotations encode. No emitted replay, generator, std trust boundary,
verifier, quota gate or startup configuration changed.

## What this isolates

The new `scripts/charon/replay_emitted/prusti-receiver` crate uses an untrusted
Rust `Counter` with a verified-intent increment contract. Four independent
feature selections expose (1) inherent receiver, (2) generic trait receiver,
(3) a postcondition containing match, and (4) a quantified mutable-receiver
capture. It deliberately has no trusted functions or external std contracts.
This reduces the question before returning to generic `IntoIter::next`.
A passing toy would not establish std correctness, tail preservation, carried
Vec permissions/capacity or first-error replay semantics.

## Tested so far

- `rustfmt --edition 2021 --check scripts/charon/replay_emitted/prusti-receiver/src/lib.rs` and `git diff --check`: pass.
- trs `j261220032637789-3750102-0`: cargo-prusti exits127 before compilation.
  The installed wrapper's exact executable target
  `/mnt/ssrhdd/tools/prusti/prusti-dev/target/release/cargo-prusti` is missing.
  Its referenced README-local.md is also absent. Board event on1737 requests
  the current documented path. This is not unsupported encoding, failed
  verification or successful rejection of a semantic negation.
- trs `j261220033911634-3841947-0`: normal cargo test exits0; four tests exercise
  six valid starting states each, including0 and u32::MAX-1. These are concrete
  operational witnesses, not proof of satisfiability for an encoded contract.
  Ordinary cargo expands the contract macros without verifying specifications.

## Exact continuation

Once the board supplies the installed Prusti path, run each selection separately
with `PRUSTI_CHECK_OVERFLOWS=true`, through trs interactive4G2CPU:

```
cargo-prusti --manifest-path scripts/charon/replay_emitted/prusti-receiver/Cargo.toml
cargo-prusti --manifest-path scripts/charon/replay_emitted/prusti-receiver/Cargo.toml --features trait-probe
cargo-prusti --manifest-path scripts/charon/replay_emitted/prusti-receiver/Cargo.toml --features match-probe
cargo-prusti --manifest-path scripts/charon/replay_emitted/prusti-receiver/Cargo.toml --features quantifier-probe
```

For each passing positive, add `vacuity` to that exact feature set. Require the
negated equality assertion to fail verification, without compiler, unsupported,
internal or missing-tool errors. A missing tool must not count as negation
success. Retain all sources, flags and logs before trying the corresponding
external iterator pattern. Never change the verifier or trust replay to fit it.

**Prusti: not run (missing binary). Lean: missing for this exact probe.** Earlier
strict Lean replay-model evidence is unchanged and has not been rerun here.
Full source correspondence, independent refinement review and gen_ok remain open.

**Construal:** distinguishing inherent, trait, match and quantifier contexts may
locate the failed encoding; this is an experimental question, not its answer.
