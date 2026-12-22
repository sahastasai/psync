# #1796: the minimal shape of #1790's Vec permission failure

## Hear it as it is

#1790 r2 ran Prusti on the captured emitted rest loop with supplied `Vec`
arguments and a length-only postcondition. It stopped with
`full_id: "invariant.not.established:insufficient.permission"` on
`out: &mut Vec<u32>`. The activity asks to "minimize this exact diagnostic and
compare borrowed/owned carried state only in diagnostic fixtures", keeping the
native distinct/repeated/two-error status and state checks and the source
provenance.

## Reflect

What am I taking for what? An internal error that names `Vec` is not yet a fact
about `Vec`, about iterators or about the emitted block. Each of those is a
separate variable, so the ladder varies one at a time: loop form (`for` over a
`Vec` / `while` with a counter / no loop body), carried state (`&mut` /
owned / `&mut` not written in the loop) and the element type (`Vec<u32>` /
`u32`). The specification is a fourth variable: `full_noensures` drops it.
A fixture that Prusti accepts with no specification may be accepted vacuously.
r2 adds an unprovable `ensures(false)` to every accepted shape. A real check
must reject it.

## Make it real and checked

[`vec1796-ladder.sh`](../../../scripts/charon/replay_emitted/vec1796-ladder.sh)
builds 12 crates, each with its own native and Prusti target directory. `full` is
r2's `source/` copied, and `cmp` checks it byte for byte against the committed
r2 files. `full_noensures` and `full_owned` change only `lib.rs`. The script
checks that `replay_block.rs` (the included emitted loop) is identical in all
three. Fixture sources and hashes are in `r1/fixtures` and `r1/fixtures.sha256`.

**Tested (r1, trs `j261222000647363-820637-0`, exit 0, peak 1.40 GiB,
492 CPU-seconds):** every fixture compiles natively. `full` runs r2's three tests
and passes all 3 (status and retained state for distinct, repeated, two_errors).
Prusti processed every crate (`Checking …` line present):

| Fixture | Loop | Carried state | Prusti |
|---|---|---|---|
| full (r2 byte copy) | emitted `for` | `&mut Vec<u32>`, pushed | 101 `insufficient.permission` |
| full_noensures | emitted `for` | `&mut Vec<u32>`, pushed | 101 `insufficient.permission` |
| full_owned | emitted `for` | owned `Vec<u32>`, pushed | 0 |
| for_borrowed | `for x in Vec` | `&mut Vec<u32>`, pushed | 101 `insufficient.permission` |
| for_borrowed_u32 | `for x in Vec` | `&mut u32`, assigned | 101 `insufficient.permission` |
| for_borrowed_untouched | `for x in Vec` | `&mut Vec<u32>`, pushed after the loop | 0 |
| for_owned | `for x in Vec` | owned `Vec<u32>`, pushed | 0 |
| for_none | `for x in Vec` | none | 0 |
| while_borrowed | `while i < n` | `&mut Vec<u32>`, pushed | 101 `insufficient.permission` |
| while_borrowed_u32 | `while i < n` | `&mut u32`, assigned | 101 `insufficient.permission` |
| while_borrowed_untouched | `while i < n` | `&mut Vec<u32>`, pushed after the loop | 0 |
| while_owned | `while i < n` | owned `Vec<u32>`, pushed | 0 |

Each failure is the single `[Prusti: internal error]` with the same `full_id`.
Per-fixture logs are `r1/<name>.prusti.log` and `r1/<name>.native.log`. The
summary is `r1/summary.tsv`.

**Minimal reproduction (tested):**

```rust
pub fn f(n: usize, acc: &mut u32) { let mut i = 0; while i < n { *acc = 1; i += 1; } }
```

The failure does not need `Vec`, an iterator, the emitted block or a
specification. It needs a `&mut` parameter that is written inside a loop body.
The same `&mut Vec` written only after the loop passes, and so does the same
write through an owned binding.

## What this does and does not establish

**Tested:** the minimal unsupported boundary of the installed Prusti
(`prusti-dev 682edd0`, `nightly-2026-08-15`) is a `&mut` parameter written in a
loop. #1790's failure is an instance of that boundary. It is not specific to
`Vec`, the iterator, the emitted block or its specification. This is the
activity's first acceptance alternative.

**Not yet established:** that the passing shapes are real checks. r2
(`vec1796-controls.sh`) adds `ensures(false)` or `body_invariant!(false)` to the
accepted owned and untouched shapes; each must fail with a Prusti verification
error. It also tries `body_invariant!(true)` on the minimal failing fixture.
(r2 now has a result; see below.)

**Tested (r2, trs `j261222002013053-961818-0`, exit 0, peak 1.25 GiB,
216 CPU-seconds):** all five controls compile natively and Prusti rejects each one with
`[Prusti: verification error]` (exit 101): `for_owned_false`, `while_owned_false`,
`while_owned_inv_false`, `for_borrowed_untouched_false`, `full_owned_false`.
So r1's passes are real checks, not vacuous ones. Logs and hashes: `r2/`.

**Tested, and new:** `while_borrowed_u32_inv` adds only `body_invariant!(true);`
to the minimal failing fixture. The `insufficient.permission` internal error
disappears. Prusti reaches semantic verification and reports
`assertion might fail with "attempt to add with overflow"` at `i += 1`. The
boundary is therefore Prusti's *automatically inferred* loop invariant for a
`&mut` written in the body, not `&mut` state as such. **Construal:** the
overflow report is expected, because a `true` invariant forgets `i <= n` across
iterations. It is not a counterexample to the loop.

**Consequence for the emitted loop (construal):** the included block has no
`body_invariant!`, and adding one means editing the emitted text. That would
break the byte-identity source link. Next: (1) confirm the minimal fixture
verifies with `body_invariant!(i <= n)`, plus a failing negation and a
body mutant; (2) decide whether an invariant-annotated copy of the block,
diffed against the emitted one, is an acceptable diagnostic. It can never
stand in for the emitted source.

**Lean source-link boundary (strict):** no Lean artifact is produced or changed.
None of these fixtures is linked to the #1737 Lean decoder roots, and
`full_owned` is a diagnostic variant, not the emitted source. No contract on the
emitted loop is proved in Rust or Lean, and there is no `gen_ok` claim.

**Construal, why owned state cannot close the contract here:** the included
block uses `?`, so its enclosing function must return `Result<(), u32>`. With
owned state, the retained vector cannot be returned on `Err`, and the
two-error case's state `[44, 1]` becomes unobservable. Status-only contracts
need element observation of `Vec<Item>`, which #1790 r1 found impure
(`Index::index`). An owned-state contract with mutant controls would therefore
change the observed obligation. It would not verify the emitted one.

**Limits:** no production emitter or runtime change, no trusted functions, no
`Vec` library model, no weakened gate. Fixtures live under `docs/evidence` only.

Reproduce: `bash scripts/charon/replay_emitted/vec1796-ladder.sh TAG` and
`bash scripts/charon/replay_emitted/vec1796-controls.sh TAG` (needs r1), each
through trs with `SCRATCH_ROOT` on SSD. Each run refuses an existing evidence dir.
