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
  `replay ∘ map enc = sequential` in Lean. The initial pass reported a missing Prusti toolchain; the measured current failure below supersedes that report.

## State observation follow-through (2026-12-17, #1737 slot2)

### See it how it is
**Tested:** the old Result<Vec,Err> equality discards Vec on Err. A state-visible
wrapper over the same emitted block now checks `(Result<(),Err>, Vec)` and the
emitted prefix closure constructs the tested tuples with a supplied ready read
outcome. r2 trs j261218042521870-3897712-0 passes 45 root +2 legacy +4 state tests,
including1,023 finite state cases. No universal source theorem follows.

### See it better than it is
Ask what remains observable on an early return before choosing the comparison.
**Missed:** direct Eq on constructed/reparsed syn ASTs failed in r1; normalizing
through the actual expansion serializer fixes the representation mismatch.

### Make it how you see it
Completed: real-emitter capture freshness, prefix slice syntax check and finite
state tests in replay_emitted/state-gate.sh. Open on #1737: compiling state and
decoder mutants, actual installed Prusti gate and negation controls, source-derived
Lean value semantics. The Prusti wrapper and binary now exist; the old missing
installation statement is historical and requires a new probe.

**Tested follow-through:** r4 has46root+2legacy+4state tests and six compiling
semantic mutants. Four mutants pass the old tests but fail the new state/source
decoder checks. The unchanged baseline compiles and passes first. Copies of
Branch/Rethrow are compared with the actual runtime, avoiding a stale stand-in.
**Measured:** actual Prusti exists and exits101, not "tool missing". Removing only
the async prefix wrapper in a scratch source isolates one remaining Vec loop
permission diagnostic (r5, j261218045343272-4103075-0). No semantic contract or
negation pass follows. Keep the exact source and source observer when choosing
an ownership/value abstraction; an easier handwritten loop would change the
question. Lean/Prusti refinement and independent review remain open on #1737.

## 2026-12-18: a translator fix needs a regression on the old inputs

**See it how it is.** 9f73a25 taught `llbc2lean.py` Charon 0.1.341's linked names and was
checked on the new sync LLBC only. Re-extracting the three crates whose Lean is committed
showed a second schema change, in constants, that crashed every one of them.
**See it better.** When a translator is patched for a new tool version, run it on the inputs
behind every committed output and diff the output, in the same commit as the patch.
**Make it how you see it.** `regress-llbc2lean.sh` is that gate: identical output is required
from the new translator, a failure from the old one, and a detected cross-file control.

## 2026-12-20: a mutant that "passes" may not have been checked

**See it how it is.** The decoder controls ran positive, negation and a body mutant through
`cargo-prusti` with one `CARGO_TARGET_DIR`. The mutant's `src/lib.rs` was edited before the
positive run, so its mtime was older than the fingerprint that run left; cargo, which records
dep-info paths relative to the package, judged the mutant fresh and Prusti never saw it
(`mutant-r3`: exit 0, `Finished` in 0.31s, no `Checking` line). The script's gate rejected the
run, so no false claim was made. **Tested** fix (r4): one target dir per control and a required
`Checking decoder_contract1737` line in each log; the mutant then fails the postcondition (101).
**See it better.** A control is evidence only if it ran on its input. Check that the tool
processed the changed file, not only its exit status.
**Make it how you see it.** `decoder-controls.sh` enforces both; the freshness check applied
to the r3 logs rejects `mutant-r3`. Other control scripts that share a target dir across a
positive and an edited copy should be checked for the same mtime ordering.
