# The emitted single-prefix replay through Charon (#1737)

**What it is.** `src/replay_block.rs` is the `for __psync_item in __psync_items { .. }` loop that
`psync-expand` printed for `tests/loop_correspondence.rs::emitted` (one `read_item(..).await?`
prefix, synchronous rest `out.push(value)`), at candidate b2f4067. `extract.py` slices it from
`docs/evidence/1737/expand.json` (trs j261215220300667-3935702-0) with one textual rewrite,
`::psync::__private::` to `rt::`; `rt` copies the called items from `src/graph_rt.rs`.

**Decoder (construal, hand-read from the emitted prefix closure).** An outcome `Ok(v)` becomes
`Ok((None, Some((v,))))`; `Err(e)` becomes `Ok((Some(ResultResidual(e)), None))`. The outer `Ok` is
the no-panic case. Tuples `(None, None)` panic at `unwrap`; `(Some, Some)` rethrow. Neither is an
image of the decoder, so the contract says nothing about them.

**Contract (tested).** For every outcome vector `os` and carried `out`,
`replay(map enc os, out) == sequential(os, out)`: push values in input order, return the first
input-order `Err`. Named cases: distinct values, repeated values (5,5,5), two errors (91 before 92,
and 92 before 91), empty. The exhaustive check covers every vector of length ≤ 4 over
{Ok 0, Ok 1, Err 7, Err 8} with two initial states (682 cases). `gate.sh` checks drift, then that
2/2 pass, then that the mutant (exit replay deleted) fails 0/2. It fails by panicking at `unwrap`,
not by returning a wrong value. Overflow does not arise (no arithmetic in the block).

**Charon (measured).** Charon 0.1.341 (`/nix/store/r1jf…-charon-0.1.341`) needs
`CHARON_TOOLCHAIN_IS_IN_PATH=1` with its nightly-2026-11-25 toolchain on PATH and in
LD_LIBRARY_PATH (`/nix/store/0vgy…-rust-default-1.102.0-nightly-2026-11-25`). Without these it
panics looking for rustup. `charon cargo --preset=aeneas` exited 0 (trs j261215222350645-4108451-0)
and wrote replay_emitted.llbc, sha256 9f5f04ac400e010d8aa158a9f32476f94f489ea11d1b2bb1b231a3573aa1a97c (not committed; regenerate). A sysroot build in the log
reports `linker cc not found`, which was not fatal. Log: docs/evidence/1737/charon.log.

**llbc2lean (tested): unsupported.** `python3 ../llbc2lean.py replay_emitted.llbc replay` exits 1 with
`KeyError: 0`. In 0.1.341, item names are hash-consed parent-linked `{parent, elem}` records, not
the element lists of 0.1.330. The script cannot even select the crate's functions.
`inventory.py` resolves the new names. Its listing of `replay`'s body (docs/evidence/1737/inventory.txt) shows
what a translation must cover beyond that schema port:

| Construct in the emitted replay | Existing fragment |
|---|---|
| `Loop`, `Break`, `Continue`, `Switch`, `Discriminant` | top-level loop supported since #1274; enum discriminants not modelled |
| `Vec::into_iter`, `IntoIter::next` (the `for`) | body-less library calls: refused |
| `Vec::push` (the rest) | body-less: refused, needs a list-valued place |
| `Option::unwrap`, tuple/Option/Result aggregates by value | by-value aggregates refused |
| `Result::branch` / `from_residual` (the `?` on `rethrow`) | body-less: refused |
| `rt::Rethrow::rethrow` (trait impl method) | trait dispatch not handled |
| `rt::resume` (`-> !`), `item_at`/`exit_at`/`rest_at` (no-ops) | crate calls with reference args only |
| 66 `Drop`, 57 `UnwindTerminate` | unwinding refused |

`Footprint.Stmt` is a footprint language over integer places. It cannot state that the
*value* returned equals a fold. A semantic replay theorem needs a value semantics, for example Aeneas's
Lean output from this same LLBC or a new value fragment. It must not be a hand-written Lean copy of the block.

**Open.** Lean replay theorem (allowed axioms), Rust Prusti contract with overflow checks and a
failing negation probe (the initial missing-tool report is superseded by the measured diagnostics below), provenance of the outcome
vector (join/pool refinement), panic payloads, and the decoder as a checked property of the
emitted prefix closure instead of a hand-read one.

## State-visible boundary (slot2 continuation, 2026-12-17)

**Tested:** `tests/loop_replay_source.rs` invokes the actual emitter on the
original annotated function and compares its published syntax with the capture.
It then checks both included slices (prefix closure and replay) modulo only the
`::psync::__private::` to `rt::` path substitution. This catches a stale capture;
it is a syntax freshness contract, not a Rust/Lean refinement proof.

`emitted_prefix` executes that closure using a ready supplied outcome at the
`read_item` call boundary. This tests the real tuple construction against `enc`;
it does not establish how the actual async read produces its outcome.
`replay_state` borrows the carried vector and includes the exact replay block,
returning `Result<(), u32>`. Its observer is `(return, carried vector)`, so the
vector remains visible on Err. Four tests cover 1,023 finite vectors/initial
states, named distinct/repeated/two-error cases and max-u32 values. The explicit
stop witness retains `[44, 1, 2]` after `[Ok(1), Ok(2), Err(91), Ok(3), Err(92)]`.
The original owned-Vec result erases this distinction on Err: an extra state
write before returning the same error is invisible to return-only equality.

**Tested acceptance:** `state-gate.sh` via trs j261218042521870-3897712-0
exited0 (`STATE1737_PASS`), 45 root tests + two legacy replay tests + four state
tests; historical exit-drop control still fails both legacy tests. Resource
record: 0.24GiB peak and 2CPU-s, not a productivity measure. Log:
`docs/evidence/1737/state-20261217/r2.log`.

**Missed:** r1 directly compared emitter-constructed ASTs with reparsed ASTs and
failed on punctuation representation. The assumption was that syn's structural
Eq identifies those forms. The question "what representation does psync-expand
actually publish?" would have caught it. r2 round-trips through the actual
prettyplease serialization before comparing. Failed r1 receipt is retained.

**Open after r2:** compiling mutants and the current Prusti probe were addressed
in r4/r5 below. Lean value semantics/source refinement, formal Rust postconditions
and negation controls, runtime provenance and independent review remain open.

### Compiling controls and current Prusti boundary

**Tested:** r4 (`j261218044120122-4009968-0`) repeats the state gate with
46 root tests (including exact source images of the five Branch/Rethrow items),
two legacy and four state tests. `mutants.rs` first compiles and accepts the
unchanged source. All six independently compiled mutants then fail the three
intended state obligations: extra write on error, clear state on error, reverse
replay, drop rest, wrong decoded error, wrong decoded value. Four of these still
pass the legacy tests; only reverse and drop-rest fail the old observer. Sources
are deterministic scratch transformations, with per-case compile and test logs
in `state-20261217/mutant-runs`. These are finite tests, not proofs.

**Measured:** the installed Prusti tool now exists. With overflow checks enabled,
`/mnt/ssrhdd/tools/prusti/bin/cargo-prusti --manifest-path
scripts/charon/replay_emitted/Cargo.toml` exits101. It reports unsupported
Coroutine type encoding (`rust_ty.rs:490`) plus a carried-Vec loop permission
invariant. r4's combined job therefore fails101 despite `STATE1737_PASS` in its
state log. No Prusti pass is inferred from the other functions or from the tests.

`sync_probe.rs` removes only the experiment's `emitted_prefix` async wrapper to
materialize a scratch crate; the replay block and synchronous functions stay
unchanged. r5 (`j261218045343272-4103075-0`, overflow checks enabled) again exits101,
now with just `invariant.not.established:insufficient.permission` for the mutable
Vec loop. This isolates a synchronous blocker independently of coroutine support.
Saved sync source and logs are beside the receipts. Peak0.53GiB/37CPU-s.

**Current gate status:** Prusti unsupported for this unchanged state-visible
replay (permission invariant diagnostic); semantic postcondition and its failing
negation probe remain missing. Lean source-derived value refinement remains
missing, with its strict allowed-axiom requirement unchanged. Neither raw probe
had a semantic postcondition; neither is a verification result. Do not turn an
unsupported source into a trusted function or weaken the emitted loop to obtain
an exit0. Next establish Vec iterator/ownership contracts or extract a checked
value fragment linked to the exact source, then require positive and negative
formal gates. Runtime provenance, panic payloads and whole-loop gen_ok remain open.

**Measured (r6, 2026-12-18):** Charon0.1.341 extracts the synchronous replay
(`has_errors=false`); `llbc2lean.py` stops at `KeyError: 0` because 0.1.341
encodes item names as hash-consed linked paths. `llbc_inventory.py` resolves
them: `replay_state` is one Structured loop over `Vec::into_iter`/`IntoIter::next`
with `Vec::push` and `?`-desugared `Result::branch`/`from_residual`; every reached
`core`/`alloc` function is `Opaque`. So the Lean side needs (a) the translator to
read linked names and (b) explicit, gate-visible models of those nine opaque
functions, before any value refinement of the actual source is possible. The
inventory check has a negation control (loop removed is rejected); it is a
structural check, not a semantic one.

**Tested (regression, 2026-12-18):** `regress-llbc2lean.sh` re-extracts the committed
crates `drain`, `replay` and `replay_ow` with Charon 0.1.341 and translates each with the
current and the pre-patch (b2f4067) `llbc2lean.py`. The first run showed that 9f73a25's
name fix was not enough: all three crashed in `const_value` (`KeyError`), because 0.1.341
hash-conses a constant as `[id, {"kind", "ty"}]` instead of `[id, [kind, ty]]`.
`const_kind` now reads both shapes. With it, all three outputs are byte-identical to the
committed `verify/CharonDrain.lean`, `CharonReplay.lean` and `CharonReplayOw.lean`. The pre-patch
translator still fails on all three (`KeyError: 0`, names), and a cross-file diff
control is detected (trs `j261218114117318-3065889-0`, `REGRESS1737_PASS`; receipts in
`docs/evidence/1737/regress-20261218`). On the r6 sync LLBC (sha256 e31d1b62…, unchanged),
translation still stops at `enc: unsupported: switch on Discriminant (enum match)`. This
is a regression of the footprint translator only; no value semantics is claimed.

**Measured/tested (Aeneas, 2026-12-19):** the existing Aeneas build paired with Charon 0.1.341
(`aeneas b89ab1e`, `/nix/store/07yfy51n…-aeneas-0.1.0`) translates every function of the sync
crate except `replay_state` and `replay`, which become `sorry` with *"Not allowed to expand
enumerations with several variants"* at `replay_block.rs:5`. The reference fold `sequential`
translates in full, with Aeneas Std models of `Iter::next`, `branch`, `from_residual` and `Vec::push`.
`-loops-to-rec` and `-loops-no-rec` do not change the error. `aeneas-isolate.sh` (trs
`j261219063433839-2948241-0`, exit 0, `AENEAS1737_ISOLATE_DONE`) re-extracts four scratch
copies of the block. V0 (unchanged) reproduces LLBC sha256 `e31d1b62…` and the error, which is the control.
V1 replaces only `Err(p) => rt::resume(p)` with `Err(p) => match p {}`, and V2 makes the binding
an irrefutable `let Ok(..)`. Both translate with no error and no `sorry`. V3 removes the exit block
and still fails, so the trigger is exactly the call to the `!`-returning `rt::resume` on the
uninhabited `Err` arm. V1 is the body of `rt::resume` inlined (`Payload = Infallible`). Aeneas then gives
`replay_state_loop.body` over `IntoIter::next`, `Option::unwrap`, `Vec::push` and the
`?`-desugared `Rethrow`/`branch`/`from_residual`, with the carried `out` returned on both `Ok`
and `Err`. The uninhabited arm is `fail panic`. Receipts: `docs/evidence/1737/aeneas-20261219`.

**Not established:** the V1 Lean has not been elaborated yet. No Aeneas Lean library is installed here,
so whether `IteratorIntoIter.next` and the other names resolve to definitions or to axioms is unchecked.
V1 is a source edit, not the emitted text. Using it needs a stated equivalence
(`rt::resume` is `match payload {}` in this variant) or an emitter change, and the emitter change is not
authorized by this research step. No refinement theorem against `sequential` exists yet.

## Current follow-through (2026-12-20 UTC, #1737)

The isolation-time "not established" paragraph above is historical. V1 has now
elaborated (be5f131), and replay/refold equivalence has been proved within its
Aeneas model (566620f). The original V0 translator failure remains current.

**Tested/proved within the model:** `never-20261219/README.md` under
`docs/evidence/1737/` records the exact one-arm source delta, 1,024 finite
original/V1/sequential carried-state comparisons, four Never/congruence lemmas,
25 strict axiom reports and seven rejected mutants. Zero-axiom output is now
recognized by the axiom gate; sorry remains rejected. These do not prove the
Rust compiler, extraction or translation correct, nor admit std panic payloads.

**Prusti: pass for two diagnostic std-boundary clients**, with explicit trusted
Vec push/into_iter sequence contracts and both negations rejected; see
`docs/evidence/1737/prusti-vec-20261219/README.md` and the probe's VERIFICATION.md.
**Lean: missing for that probe's exact source.** The unchanged emitted replay's
Prusti permission invariant and semantic contract remain open, as do iterator
next contracts, runtime provenance, independent whole-source review and gen_ok.
