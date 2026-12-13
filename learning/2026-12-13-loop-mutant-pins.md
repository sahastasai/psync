# Named loop mutation pins

## See it how it is

Sarasvati #1509 asks whether loop mutants are pinned by a gate. The inherited
mention audit associated comments with their preceding declarations and treated
`m0` as a substring pin. Those associations are not a mutant inventory.
Added exact control axiom reports and two targeted source mutations: remove the
independence premise of `prefetch_correct`, and restore the ordinary rest argument
so `mutant_breaks_fold` loses its next-slot alias witness. Require errors inside
the named declaration, after successful unmodified elaboration.

**Tested:** bash syntax and git whitespace checks pass. **Missed:** initial trs
job j261213135956559-2225136-0 exited 127 because `lake` was not on the service
PATH. The gate now resolves the repository-pinned toolchain like lean-gate.sh.
The corrected run, trs j261213141510250-2328010-0, exited 0 with LOOP_SRCMUT_PASS. Both axiom reports matched exactly. The mutants failed inside their named declarations: prefetch_correct (Loops.lean:143) and mutant_breaks_fold (CharonReplayEq.lean:44).
Governed consult timed out (124); no independent finding was adopted.

## See it better than it is

Ask whether each audit row identifies a declaration, a source mutation, or only
a comment. Check batch toolchain resolution before queuing compilation.

## Make it how you see it

Added the gate to Lean CI and documented its two-property scope in verify/README.
The historical audit's counts have been corrected: 53 mention pairs are not mutants, and m0 was a false positive. Other loop theorem coverage remains a separate audit obligation.
No Rust/RHDL source changed; Prusti is outside this patch's scope.
