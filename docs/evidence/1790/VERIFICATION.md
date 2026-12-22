# #1790 verification ledger

| Obligation | Status | Evidence |
|---|---|---|
| Included-loop source identity | tested | positive/negative/r2 cmp equal; mutant differs only push argument |
| Native status and retained state | tested | r1 positive3/3; r2 isolation3/3 |
| Native negation/body controls | tested | each compiles and fails3/3, distinct targets |
| Prusti full value contracts | unsupported | r1 all101: impure Index::index specs and MaybeUninit constructor union |
| Prusti supplied-Vec length contract | unsupported | r2 exit101: invariant.not.established:insufficient.permission |
| Formal negative controls | missing | no formal control reaches semantic verification |
| Lean whole-rest-loop refinement | missing | not attempted; historical #1737 translator/opaque-library boundary stands |

**Tested:** no production emitter/runtime changes, trusted annotations, library
substitutions or weakened existing gates. prusti: unsupported; lean: missing for
this new rest-loop contract. No gen_ok closure. The activity closes only its
explicit unsupported-investigation alternative.

Reproduce r1: rest1790 prepare ROOT OUTPUT; rest1790 run OUTPUT TARGETS.
Reproduce r2: rest1790 isolate ROOT OUTPUT; cargo test --offline --manifest-path
OUTPUT/Cargo.toml; PRUSTI_CHECK_OVERFLOWS=true timeout240 cargo-prusti --offline
--manifest-path OUTPUT/Cargo.toml. Use distinct native/formal targets and trs
admission. Exact commands, exits and resources are in r1/trs* and r2/trs*.
The probe-driver exit0 reports receipt completion, never semantic acceptance.

**Construal, next useful research:** minimize the supplied-Vec mutable-borrow
permission failure while retaining source provenance and full native status/state
checks. Compare borrowed/owned carried state in diagnostic fixtures only. A
variant is not a production rewrite, source refinement or authority to trust Vec.
