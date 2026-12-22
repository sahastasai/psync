# Pipeline guard as an Exits exit (#1542–#1545)

## See it how it is

**Problem.** A depth-one prefetch issues `read (i+1)` before `body i`. When `body i` writes
what iteration `i+1` reads, the prefetched value is stale. GOALS §2 asked: is the prefetch a
speculation that is discarded unless a guard agrees, and if so, is the guard an Exits exit?

**Proved (Lean, `verify/LoopPipeGuard.lean`, `verify/LoopPipeExit.lean`; axioms propext, Quot.sound):**
- #1542 `gpipe_correct`: the guarded pipeline equals the loop. `upipe_silent_correct`: the
  *unguarded* pipeline equals the loop when the guard never fires (`Silent`).
- #1543 `upipe_checked_correct`: it suffices to check the guard on the unguarded run itself
  (`SilentU`), so a replay can check after the fact and need not recompute.
- #1545 `pipe_exits_commit`: iteration `i` is an Exits `XOp` whose exit is `clash i`; a silent
  replay makes `seqX` equal the unguarded run with no exit (`seqX_of_firstExit_none`).
- Mutants: `gpipe_mutant_fires`, `mutant_not_silent(U)` and `mutant_exits` (exit recorded at 0)
  show the body that writes the next read is caught.

**Tested:** trs j261213200919036-276584-0 RUN1545_PASS; j261213201122991-293018-0 `All` rc0.

## See it better than it is

The first instinct was to instantiate `exits_commit` itself. Its slot and reorder side
assumes disjoint footprints, but pipeline iterations form one chain whose only order is program
order. Asking "which hypothesis of the target theorem does my structure *not* satisfy?" before
encoding would have pointed to `seqX_of_firstExit_none` immediately.

## Make it how you see it

Done: the guard is the exit, and a silent replay commits the loop's state.
Accepted limit: `exits_commit`'s reorder clause is not instantiated, because a chain has no
reorderings to license. Next, if wanted: a depth-`d` prefetch (exit = any clash in the window).
