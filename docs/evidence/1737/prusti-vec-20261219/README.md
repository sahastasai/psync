# Vec library-boundary contract probe (#1737)

**Tested/Prusti pass for two clients:** r3 positive job
`j261219234948071-2168597-0` exits0. With the same source and tool, negation job
`j261219235848494-2234961-0` exits101 with exactly two
`[Prusti: verification error] the asserted expression might not hold` diagnostics,
at the negated last-value property in `push_once` and `push_into_iter`.
Both jobs retain overflow checks. Logs, job records and hashes are beside this file.

Commands, from this checkout, via trs interactive,4G,2CPU:

```sh
PRUSTI_CHECK_OVERFLOWS=true CARGO_TARGET_DIR=/mnt/ssd/targets/panini-1737/prusti-vec \
  /mnt/ssrhdd/tools/prusti/bin/cargo-prusti \
  --manifest-path scripts/charon/replay_emitted/prusti/Cargo.toml
PRUSTI_CHECK_OVERFLOWS=true CARGO_TARGET_DIR=/mnt/ssd/targets/panini-1737/prusti-vec \
  /mnt/ssrhdd/tools/prusti/bin/cargo-prusti \
  --manifest-path scripts/charon/replay_emitted/prusti/Cargo.toml --features vacuity
```

The expected second failure only counts after the positive control passes.
The external contracts require push to append the supplied value, preserve all
previous elements and increase length by one; into_iter must preserve the whole
sequence. The client postconditions check appended value and length through
those calls. The precondition `len < usize::MAX` prevents length overflow.
The std implementations and Prusti's existing slice/length/index specs remain
trusted; these are declared in the probe's `VERIFICATION.md`. No existing replay
function is marked trusted. The diagnostic crate uses the installed Prusti
build's paired contracts (local dependency); `tool-commit.txt` identifies its tree.

**Missed:** r1 used specialized external declarations and Prusti rejected them:
extern specs must retain the target's generic T,A parameters. r2 used old generic
elements by value and rustc rejected non-Copy slice moves. r3 uses borrowed
snapshot equality, retaining generic coverage without adding a Copy restriction.
The two rejected logs are retained; neither was a verification or vacuity result.

**Limits:** this does not discharge the unchanged replay's mutable-Vec loop
permission invariant or its whole first-error postcondition. Iterator `next`
is not specified by this probe. **Lean: missing for this crate's exact source**;
Aeneas `push_ok` is a related value model, not its source extraction. Thus this is
not a dual-gate verified Rust deliverable, an exemption, or gen_ok acceptance.
