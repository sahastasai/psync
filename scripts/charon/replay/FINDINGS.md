# Charon probe of the synchronous loop-slot replay (#1274)

`src/lib.rs` is the replay after `JoinAllBounded::poll`, as a `while` over the slots that rethrows the first error.
Tested on 2026-12-12 with charon at `/nix/store/6r0ab21mbk480w5cir0gw7fx1cmpfacp-charon/bin`:

1. `charon cargo --preset=aeneas` gives rc 0 and writes `replay.llbc`.
2. `python3 ../llbc2lean.py replay.llbc replay` gives rc 1 with `unsupported: statement ['Borrowck']`. The statement is a MIR `FakeRead` of `i` after `let mut i = 0`. A FakeRead has no runtime effect.
3. In a scratch copy that also skips `Borrowck`, translation reaches `unsupported: statement ['Loop']`. This matches the README: llbc2lean has no loops.

## Update, 2026-12-12T19:15Z

`llbc2lean.py` now skips a `Borrowck` `FakeRead`. Any other `Borrowck` statement is still refused.
**Tested:** `python3 ../llbc2lean.py replay.llbc replay` now stops at `unsupported: statement ['Loop']`.
A unit check (`Fn.statement` on `FakeRead` gives `None`, on `{"Borrowck":{"Other":{}}}` it raises `Unsupported`) prints `FAKEREAD_SKIP_PASS`.

**Inspected (not tested):** the LLBC dump shows four more obstacles after `Loop`, in this order:
1. The loop is `loop { i < 3 ? { …; continue } : break }`, and `return 1` sits inside it. `Footprint.Stmt` has `while` but no `break` or `return`. The early exit needs a flag (`while (i < 3 ∧ ¬done)`) or a translation that duplicates the continuation, as `translate` does for `if`.
2. `ok[i]` and `val[i]` are calls to body-less `core::array::{Index,IndexMut}::index`. `llbc2lean` refuses those (`call of body-less`), and the fragment has no indexed places.
3. `s.wrapping_add(v)` in `rest` is a call to body-less `core::num::wrapping_add`.
4. `i += 1` is a checked `Add` (`{"Add": "Panic"}`). `BINOPS` already maps it to an unbounded `+`, so overflow panics are not modelled. That is harmless here, because `i ≤ 3`.

Next (before this update): translate through `suite2lean.py`'s loop path, which generated `CharonLoops.lean`, or port that loop case into llbc2lean. Then state `LoopReplay.replay_eq` against the generated body.
This probe does not cover the `async` `poll` itself.
