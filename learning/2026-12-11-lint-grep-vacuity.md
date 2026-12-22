# A lint gate that grepped the wrong text passed vacuously (#916)

Lint gate for unused simp arguments passed without checking anything.

## See it how it is

Activity #916 removed an unused `List.tail` from a `simp only` in `verify/LoopBuffer.lean`. Its gate
grepped the build log for the text "unused simp arg". Lean 4.22 prints "simp argument is unused"
instead, so the grep matched nothing and the gate passed vacuously. The build rc was 0, and the
gate said so, but the lint check had not actually run on the message it claimed to check.

Activity #936 found the miss: the build log did list two unused simp args in `LoopBuffer.lean`
(`List.headD` near line 535 and `slideStale` near line 539). Both were removed. The new gate
`check936.sh` greps the real text, and it asserts that `LoopBuffer` was rebuilt in that run.

Evidence (tested): trs j261211210005543-2213803-0, BUILD_RC=0, UNUSED=0, commit b76b0af.
Re-verified by trs j261211212220039-2367912-0 (check945.sh), BUILD_RC=0, ERRORS=0, SORRY=0, UNUSED=0.

## See it better than it is

Before trusting a grep-based gate, run it once on a log that is known to contain the finding.
If the known-bad log does not trip the gate, the gate is vacuous. The check is one line:
`grep -c "simp argument is unused" known-bad.log` must be non-zero.

Also check that the file being graded was rebuilt in the run (the log names the module).

## Make it how you see it

Completed: `check936.sh` uses the real message text and asserts the rebuild.

Remaining (accepted, no new chore): the #916 gate still exists in the lane's scripts with the wrong
pattern. It is superseded by check936.sh and is not used for any merge claim.
