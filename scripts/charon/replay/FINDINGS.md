# Charon probe of the synchronous loop-slot replay (#1274)

`src/lib.rs` is the replay after `JoinAllBounded::poll`, as a `while` over the slots that rethrows the first error.
Tested on 2026-12-12 with charon at `/nix/store/6r0ab21mbk480w5cir0gw7fx1cmpfacp-charon/bin`:

1. `charon cargo --preset=aeneas` gives rc 0 and writes `replay.llbc`.
2. `python3 ../llbc2lean.py replay.llbc replay` gives rc 1 with `unsupported: statement ['Borrowck']`. The statement is a MIR `FakeRead` of `i` after `let mut i = 0`. A FakeRead has no runtime effect.
3. In a scratch copy that also skips `Borrowck`, translation reaches `unsupported: statement ['Loop']`. This matches the README: llbc2lean has no loops.

Next: translate through `suite2lean.py`'s loop path, which generated `CharonLoops.lean`, or port that loop case into llbc2lean. Then state `LoopReplay.replay_eq` against the generated body.
This probe does not cover the `async` `poll` itself.
