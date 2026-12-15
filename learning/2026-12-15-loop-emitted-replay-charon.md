# The emitted replay, not a hand copy (#1737)

## See it how it is
The #1274 Charon probe translated a hand-written replay. #1737 needed the bytes the emitter
actually prints. `psync-expand FILE LINE` already printed them as JSON, and slicing the
`for __psync_item` block with one path rewrite gave a compilable replay. Contract tests and an
exit-drop mutant run on that block. Charon 0.1.341 then translated it, but only after I found
`CHARON_TOOLCHAIN_IS_IN_PATH` and the matching nightly. `llbc2lean` then failed on the new name schema.

## See it better than it is
I first ran Charon with a store path from an old note, which no longer existed. Next time, probe for
the binary and the `librustc_driver-<hash>.so` it links (`ldd`) before writing the run command.
I also used a pipeline whose rc was the tail's. The gate script captures each rc itself.

## Make it how you see it
- Done: `scripts/charon/replay_emitted/{extract.py,gate.sh,inventory.py,FINDINGS.md}`.
- Open (board #1737): port llbc2lean names to 0.1.341, or use Aeneas for a value semantics. Then prove
  `replay ∘ map enc = sequential` in Lean. Prusti needs an installed toolchain.
