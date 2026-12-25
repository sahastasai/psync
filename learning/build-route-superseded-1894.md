# A build route that was already documented

## See it how it is

Sarasvati #1884 added a "rerun the model proof" block to `book/src/guide/loops.md` (commit
`a76c2ab`, branch `docs/p3-fold-prefetch-contract-20261222`). The block found the pinned
`lake` under `~/.elan/toolchains` and ran `lake build PsyncVerify`, because a fresh worktree
had no `lake` on `PATH` (exit 127). That commit stayed on the local hub. PR #135 then landed
a fuller version of the same guide section on `main` (`2afbd8b`) without the block.

#1894 set out to port the block onto `main`. A search first showed that it was not needed:

- `scripts/lean-gate.sh` already takes `lake` from `verify/lean-toolchain` (or `$LEAN_BIN`),
  so it works without elan's shims. It also runs `scripts/check-axioms.sh` on the log, which
  the block did not do (`verify/README.md`, "The Lean job").
- `book/src/contributing/index.md` gives the install route (`elan`, Lean 4.22.0).

So the block was a weaker copy of an existing gate. It is superseded and not ported.
**Tested:** `scripts/lean-gate.sh` on `main` `2afbd8b` from a fresh worktree with no `.lake`
(trs job `j261223163317048-170630-0`, rc 0: "Build completed successfully", check-axioms OK on
164 `#print axioms` results).

## See it better than it is

#1866's entry already said: search the existing inventory before planning new work. #1884
searched only for a Lean toolchain, not for a script that runs it. Before documenting a
command, search the docs and `scripts/` for that command (`lake build`, `lean-toolchain`).
A shell snippet in a guide also misses the axiom gate, so it proves less than the script does.

## Make it how you see it

Done: this entry; `a76c2ab` is recorded as superseded, so no one will try to land it again.
A guide that tells readers how to recheck proofs should name `scripts/lean-gate.sh`, not
repeat the command it wraps.
