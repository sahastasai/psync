# A merge kept the modules but lost their lake roots

## See it how it is

Merging hub main 79f3938 into the P3 loops branch (9d68ec8) kept `LoopPipeGuard.lean` and
`LoopPipeExit.lean` and kept `All.lean` importing them, but the merged `verify/lakefile.lean`
roots line came from one side only and omitted both. **Tested:** a fresh `git archive` build
of `All` failed with `unknown module prefix LoopPipeExit` at `LoopPipeDepthExit.lean:1`.
Fix: add both to the `PsyncVerify` roots. **Tested:** a script check finds every `All.lean`
import and every `verify/*.lean` file named in some `lean_lib` roots (0 missing).

## See it better than it is

A clean textual merge of a one-line roots list is not a semantic merge. After any merge that
touches `verify/`, compare the module files against the lakefile roots before the slow build.

## Make it how you see it

Done: roots fixed in this commit. Remaining: fresh exact-commit `lake build All` through trs
(activity #1656) must pass before loops-6 is called buildable.
