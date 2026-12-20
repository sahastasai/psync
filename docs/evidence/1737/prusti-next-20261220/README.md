# #1737 — iterator contract and unchanged replay application, December20UTC

**Result: partial.** No full replay Prusti proof, exact-source dual-gate
acceptance or production emitter/gen_ok claim follows from these experiments.

## Tested results

- Final two existing Vec clients: positive exit0; vacuity exit101 with exactly
  two asserted-expression verification failures and no unsupported/internal/Rust
  compiler errors. Overflow checks ON. Combined job
  `j261220020910150-3183864-0` exit0; logs `final-{positive,negation}.log`.
- Unchanged synchronous replay plus accepted push/into_iter/as_slice contracts:
  `j261220020501847-3153280-0` exit101. `sync-vec.log` retains the existing
  `invariant.not.established:insufficient.permission` internal diagnostic and
  two push-capacity precondition failures (owned replay and sequential loop).
  The harness has no new semantic postcondition. This is a diagnostic, not a
  failed negation probe or evidence that the Rust program is wrong.
- Materializer compatibility: `sync-compat.log` passes. Rust checker
  `scripts/charon/replay_emitted/sync_probe_check.rs` builds the old generator
  from pinned67e7b42 and the current generator; all four plain-mode output files
  match byte for byte. Removing exactly the extra compiler feature/imports
  gives the original synchronous lib, and both replay includes remain exact.

The optional materializer invocation was:

```
sync_probe scripts/charon/replay_emitted OUTPUT \
  scripts/charon/replay_emitted/prusti/src/lib.rs
```

Cargo-Prusti invocations, via trs interactive4G2CPU with
`PRUSTI_CHECK_OVERFLOWS=true`:

```
/mnt/ssrhdd/tools/prusti/bin/cargo-prusti --manifest-path scripts/charon/replay_emitted/prusti/Cargo.toml
/mnt/ssrhdd/tools/prusti/bin/cargo-prusti --manifest-path scripts/charon/replay_emitted/prusti/Cargo.toml --features vacuity
/mnt/ssrhdd/tools/prusti/bin/cargo-prusti --manifest-path scripts/charon/replay_emitted/prusti/Cargo.toml --features next-probe
/mnt/ssrhdd/tools/prusti/bin/cargo-prusti --manifest-path docs/evidence/1737/prusti-next-20261220/sync-vec/Cargo.toml
```

## Missed hypotheses

Sources `r1.rs` through `r6.rs` and matching logs retain every attempt:

1. Whole head/tail/empty postcondition: unsupported mutable receiver dereference
   in pure code; positive clients' impossible arms are not established.
2. Move old around receiver: rustc rejects repeated moves of non-Copy `&mut`.
3. Snapshot a shared reborrow: same encoding restriction.
4. Snapshot returned slice: same encoding restriction.
5. Bind ExactSizeIterator length to remaining slice: invalid external impl spec,
   because the method is supplied by the trait's default implementation.
6. Split the nested tail quantifier into another ensures clause: still unsupported.

The final source keeps the candidate and clients behind explicit `next-probe`.
This isolates an **unsupported** experiment; it does not waive any replay gate.
The default clients retain their accepted contracts, including capacity bounds.
No replay function or new helper is marked trusted. The candidate itself would
be an additional declared trusted std boundary if supported, not proof of std.

The governed read-only consult is advisory (`consult.txt`). Its length/snapshot
suggestions were tested and not established; its repeated characterization as
an exact-source replay is interpreted here only as the diagnostic client run,
not as verification of the emitted replay. It did not prove satisfiability.

Encoder evidence: installed `prusti-encoder/src/encoders/mir_pure/place.rs:35-52`
rejects mutable reference dereference outside impure context; `mod.rs:298-302`
selects impure spec/spec-block contexts. This explains the diagnostic, but is
not a complete root-cause proof for every attempted specification.

## Remaining work

**Open, same #1737 plan3:** first isolate a supported mutable-receiver spec
pattern (including trait-impl quantifier captures) without changing the verifier
or trusting replay. Then carry actual sequence tail, capacity and Vec ownership
invariants through the unchanged replay; state its first-error status and
carried-state postcondition and require a positive proof plus failing semantic
negation. Exact Rust/source-to-Lean correspondence and independent acceptance
remain open. The earlier strict Lean model proofs were not rerun or changed.
**Lean: missing for the exact diagnostic crate and new materializer/checker.**
These Rust tools are tested research infrastructure, not dual-gate verified code.

**Reflection (construal):** transporting a std contract into a source-bound
harness does not supply a loop invariant. Failed encoding must remain distinct
from a false semantic property or a successful negative control.

## Final regression

**Tested:** final diagnostic+Rust job j261220021519115-3223987-0 exits0:
`next-probe` independently reproduces unsupported mutable dereference (exit101),
and both unchanged Rust test suites pass (2Never tests +4state tests, including
1,024 original/V1/sequential state cases). This job's exit0 is diagnostic
reproduction plus tests; it is not a next/replay proof. Exact resource receipts
are the job-named txt files. Source/receipt identities are in `hashes.json`.
Baseline source commit ffbe0b2; final delivery commit is supplied on the board.
No live job/child remains after these terminal receipts.

Archive normalization: three saved outputs have trailing blank lines removed
for repository whitespace hygiene. `normalization.json` retains their raw
SHA-256 identities; the raw generated std-contract source is reproducible by
the materializer. No source tokens or diagnostic text changed.
