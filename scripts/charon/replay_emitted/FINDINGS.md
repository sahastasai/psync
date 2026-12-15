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
failing negation probe (`prusti-rustc` is not installed on this host), provenance of the outcome
vector (join/pool refinement), panic payloads, and the decoder as a checked property of the
emitted prefix closure instead of a hand-read one.
