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

## Update, 2026-12-12T19:27Z: `Loop`

`llbc2lean.py` now translates a top-level `loop { … }` as
`go := 1; ret := 0; while go { body }; if ret then nop else rest`, with two fresh locals.
Inside the body, `continue 0` ends the iteration, `break 0` clears `go`, and `return` clears `go` and sets `ret`. Nested loops and outer-depth `break`/`continue` are refused.
**Tested:** `python3 loop_check.py` translates a synthetic LLBC `while i < n { if i == bad { return 1 } s += i; i += 1 } s += 100; 0`. It runs the result under `exec`'s rules (a Python mirror of Footprint.lean, fuel 200), and compares the outputs with the loop run directly for all n < 6 and bad < 7. It prints `LOOP_CHECK_PASS`, rc 0.
`python3 loop_check.py --mutant` drops the `ret` test after the loop and gives `LOOP_CHECK_FAIL 15/42`, rc 1.
**Tested:** `replay` now stops at `unsupported: call of body-less index`, which is obstacle 2 above.
**Construal:** the Python mirror of `exec` is not the Lean `exec`. A Lean `decide` on the generated body would close that gap.
Next: array `Index`/`IndexMut` on a constant-size array, as an indexed place or by unrolling `i < 3`.

## Update, 2026-12-12T19:45Z: array `Index`

`llbc2lean.py` now handles `p = core::array::Index::index(&a, i)` on `[T; N]`, where `N` is the call's const generic. `p` is recorded as `&a[i]`. A statement that reads or writes `*p` is unrolled to `if i = 0 then s[a.0] else if i = 1 … else nop`, with a fresh condition local per element. A constant `i` picks the element directly. Rust panics when `i ≥ N`; the model does nothing there, just as it ignores overflow panics.
**Tested:** `python3 index_check.py` runs a synthetic `out = a[i]` on `[7, 11, 13]` under `exec`'s rules, with places keyed by path, for i < 5. It prints `INDEX_CHECK_PASS`, rc 0. `--mutant` (every index becomes element 0) gives `INDEX_CHECK_FAIL 4/5`, rc 1. `loop_check.py` still passes, and its mutant still fails 15/42.
**Tested:** `replay` now stops at `unsupported: by-value argument to the crate's function`. That is the call `rest(s, val[i])`, whose `v: u32` is passed by value.
**Not tested:** no committed `.llbc` exists for drain/chains/graph/late, so their output was not byte-compared against HEAD. The change applies only to calls of a body-less `index`.
Next: by-value scalar arguments. Map the callee's parameter to a fresh caller place that gets the argument's value before the call. Then run a Lean `decide` on the generated replay body.

## Update, 2026-12-12T20:00Z: by-value scalar arguments; replay translates

`llbc2lean.py` now passes a scalar argument by value (a local whose type is `Scalar`/`Literal`, or a constant). The callee's parameter `j` stays its frame place `(999, [site, j])`, and an assignment just before the call gives it the value. By-value aggregates are still refused.
**Tested:** `python3 ../llbc2lean.py replay.llbc replay` now exits 0 and writes a 121-line Lean file.
**Tested:** `python3 replay_check.py` translates `replay.llbc` and runs `replay` under `exec`'s rules. That run is a Python mirror that includes calls via σ-substitution, with fuel 400. It compares `(ret, *s, *err)` with a direct run for every ok ∈ {0,1}³, val ∈ {0,1,2}³ and s, err < 2. It prints `REPLAY_CHECK_PASS 0/864`, rc 0. `--mutant` drops the by-value copy and gives `REPLAY_CHECK_FAIL 344/864`, rc 1. `loop_check.py` and `index_check.py` still pass.
**Construal:** `wrapping_add` is modelled as an unbounded `+`, and the Python mirror is not Lean's `exec`.
Next: commit the generated file as `verify/CharonReplay.lean`, and let Lean decide its `validB`/`check` via trs. Then state `LoopReplay.replay_eq` against `body1`.

## Update, 2026-12-12T20:15Z: Lean decides `validB` for the generated `replay`

`verify/CharonReplay.lean` is now committed. It is `llbc2lean.py replay.llbc replay` output, unedited, and is a `GeneratedCerts` root and imported by `All.lean`.
**Proved (Lean v4.22, `decide`):** `PsyncCharon.Replay.prog_valid : prog.validB = true`. The summaries of `rest` and `replay` cover their compiled bodies. trs j261212201119930-2963692-0: `lake build CharonReplay` rc 0 and `check-all.sh` (All) rc 0, `BUILD_1274_PASS`.
**Limit:** `cert` is empty: `replay`'s call to `rest` sits inside the loop, so the generated schedule has no top-level call nodes, and `cert_ok`/`schedule_sound` are vacuous here. The theorem that matters is still open.
Next: relate `exec body1` to `LoopReplay.replay_eq`: for each slot `k`, one loop iteration of `body1` is an `Overlay` of `rest`'s write set by `val[k]`, given `ok[k] ≠ 0`.
