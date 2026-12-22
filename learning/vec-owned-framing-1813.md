# Owned state is a separate experiment

## See it how it is

**Tested:** #1813's owned identity and local identity snapshot pass; its negation
fails at the intended assertion. Owned push return/bounded return fail postconditions;
a local push snapshot fails its assertion. Native positive cases pass and reset
shows length decrease. The retained generated push method restores permissions
and inhabitedness but states no length relation. [Evidence](../docs/evidence/1813/README.md).
**Construal:** ownership at the caller does not supply a missing callee relation.

## See it better than it is

Inspect the actual generated call contract before naming a borrowing defect. Match
exact diagnostic obligations, not a generic compiler footer. Anchor fixture edits
to whole lines; the unique-edit guard caught a mistaken indentation premise.
Separate source/result reproduction from dependency pinning: even separate final
native/formal lock snapshots omit dependencies seen during the formal invocation.

## Make it how you see it

**Tested:** retained seven fixtures, native/formal receipts, actual Viper programs,
independent Rust audit with26 corruption controls, write-refusal checks and existing
source preservation. The governed model consult timed out; no verdict is claimed.
**Accepted limit:** this investigation characterizes an unsupported push-length
boundary. It does not prove the original replay, Lean refinement or gen_ok. A
future approach must account for actual library semantics without quietly adding
trusted postconditions. No production or library trust change was made here.

**Open follow-through:** Sarasvati #1816 owns actual formal dependency capture and
fresh-target offline identity/negation replay. It has no authorization to change
the installed verifier or add library trust. Draft evidence review: PR119.
