# Sarasvati #1813: owned Vec call framing

## Hear it as it is

Compare owned identity/push returned state and local length snapshots with #1808's
borrowed boundary. Inspect the installed call contract before attributing cause.
Parent: `3b78f17c4eab4a62c40e7a6212d80f5ddb83a30f` (includes #1808 receipts).
Issue: https://github.com/sahastasai/psync/issues/116; worker panini slot2.

## Reflect

**Construal:** borrowed push failure alone does not establish a borrowing defect.
For entry length L compare returned length >= L and an assertion after push using
a local scalar snapshot. Native checks measure concrete observable state, not a
symbolic proof. Inspect emitted call contracts, since absence of push in one
extern-spec file cannot identify the full installed model. No trusted replacement,
original emitter/runtime/captured replay change, or full Rust/Lean claim is allowed.

## Initial evidence

**Tested:** isolated worktree starts at the exact parent; no repository AGENTS.md
is tracked. Board #1813 doing, no new steering; issue #116 assigned and records
exact slot identity. Installed `alloc_spec/vec.rs` supplies len/as_slice, no push;
this source observation is incomplete until the actual generated call is checked.

## Results (owned-r2)

**Tested:** identity and identity snapshot Prusti0; identity negation assertion101;
owned push return and overflow-bounded return postcondition101; owned push local
snapshot assertion101; reset postcondition101 and native length-decrease witness.
Six nonmutant native fixtures each pass nine concrete states (lengths1/0/3 crossed
with values0/1/u32::MAX). Job j261222080332995-1037115-0 exit0 means expected
diagnostic receipts, not a blanket Prusti pass. **Measured:** peak1.14GiB,287CPU-s.

**Tested (generated source inspection):** push_return's retained Viper program
contains the actual push call and method contract. Its postconditions restore
unit/Vec permissions and inhabitedness, with no length relation. **Construal:**
this explains why a modular caller cannot derive monotonic length from that
contract alone. This is evidence about this installed encoding, not a library
soundness theorem or a claim to have excluded every additional encoding issue.
