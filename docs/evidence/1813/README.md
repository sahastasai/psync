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

### Comparison

| State / observation | Identity | Push / bound | Local snapshot |
| --- | --- | --- | --- |
| Borrowed (#1808, retained baseline, not rerun) | Pass | Postcondition101 | Assertion101 |
| Owned (#1813, fresh) | Pass | Postcondition101 | Assertion101; identity snapshot passes |

**Tested:** independent Rust audit checks all seven source/receipt pairs and rejects
26 corrupt diagnostic cases (wrong codes, wrong obligations, invalid/internal
errors). Native reset is a real state change; with no positive push proof it cannot
validate a push proof. Identity negation validates only the identity property.

### Reproduction and limits

Run the diagnostic experiment with fresh evidence and scratch names:

```sh
trs run --name panini1813-replay --class interactive --mem 2G --cpus 2 --timeout 20 \
  --dir "$PWD" --env SCRATCH_ROOT=/tmp/panini1813-fresh \
  -- bash -c 'rustc --edition 2024 scripts/charon/replay_emitted/vec1813.rs -o /tmp/vec1813-fresh && /tmp/vec1813-fresh replay-fresh'
rustc --edition 2024 scripts/charon/replay_emitted/audit1813.rs -o /tmp/audit1813
/tmp/audit1813 docs/evidence/1813/owned-r2
```

The runner uses ordinary Vec and the installed wrapper with overflow ON; targets
are distinct by fixture and native/formal mode. Native checks are offline; formal
resolution uses the network with30s HTTP timeout/one retry. Both final native and
formal lock snapshots are retained, but **tested inspection:** both omit dependencies
such as libc/getrandom visible in formal compile logs. They do not freeze the
formal dependency graph. Reproduction of source and results is distinct from fully
pinned dependency reproduction. Tool binary/source identities are recorded.

**Tested:** unsafe/empty/existing names refuse; previous summary stays byte-identical.
Original library/emitter/runtime and captured sources remain unchanged from parent.
Generated Viper remains byte-for-byte raw, including its trailing whitespace;
authored-source formatting and learning checks pass. Initial failed r1 and audit
misclassification are preserved in MISSED.md. No jobs remain after owned-r2.

**Prusti:** identity pass; push length fail. **Lean: missing.** No Rust+Lean verified
replay, value/termination proof, library soundness theorem, source refinement or
gen_ok closure. No new trust boundary, merge, production release or external message.

**Reflection (construal):** a caller's returned ownership did not supply the missing
semantic relation in its callee contract. The generated call contract is a better
defined object of inquiry than the initial label “borrowed length failure”. A new
proof approach must explicitly account for the actual library semantics; adding
a trusted push postcondition would be new trust and is not authorized by this task.

**Continuation:** Sarasvati #1816 captures the actual formal dependency graph and
checks offline identity/negation replay in a new isolated worktree. This is a
reproduction task, not another completed owned/borrowed diagnosis. Draft review:
https://github.com/sahastasai/psync/pull/119 (base: recorded #1808 branch).
