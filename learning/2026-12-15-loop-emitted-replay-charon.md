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

## 2026-12-19: a source rewrite needs evidence at both boundaries

### See it how it is
**Tested:** replacing `resume(p)` with its empty-match body lets Aeneas translate
the no-std replay. The V1 replay/sequential theorem was checked in the preceding
pass (566620f). A model theorem alone does not bind the changed Rust text.
The new `tests/never.rs` checks the complete one-arm source delta and compiler
type of `resume`, then compares return and carried state for original, V1 and
sequential on 1,024 cases. Six tests pass, including the four existing state
tests (trs j261219231546096-1923670-0, exit0).

### See it better than it is
**Construal:** ask which part is a source fact, which part is a theorem inside
the translated model, and which compiler/extraction assumptions still connect
them. The governed review independently raised that distinction. A proof about
an empty arm cannot justify changing the reachable Ok branch.

### Make it how you see it
Completed: exact V1 fixture, source-drift controls and finite state comparisons
in the existing Rust research crate; included in `state-gate.sh`. Evidence:
`docs/evidence/1737/never-20261219/`. Open on #1737: check the empty-type Lean
lemmas and inhabited/reachable-branch controls, then the Prusti semantic
contract/negation probe. These tests do not close Rust semantics, extraction or
whole-emitter `gen_ok`; the production emitter remains unchanged.

### Checked follow-through, 2026-12-20 UTC

**Proved within the model/tested:** four Never/congruence lemmas plus the prior
21 replay lemmas pass the strict axiom gate; all seven mutants fail as intended
(trs j261219235848491-2234976-0, exit0). **Missed:** the gate recognized only
nonempty axiom reports, so a theorem needing no axioms failed its count. The
reflection question was: what does Lean actually print for zero dependencies?
The parser now admits that explicit form; the sorry mutant still fails.

**Prusti tested:** two append/value/length clients pass under declared trusted
std push/into_iter sequence specs, with overflowON; both negated last-value
assertions fail verification. The first two attempts failed before verification:
external specs cannot specialize library generics, and old generic elements
must be borrowed rather than moved from slices. Exact source/logs and remaining
trust boundaries are in `docs/evidence/1737/prusti-vec-20261219/README.md`.

Completed: these model and library-boundary probes. Still open on #1737: apply
ownership/iterator-next contracts to the unchanged replay, prove its semantic
postcondition with a failing negation, and obtain full source refinement review.
The diagnostic crate lacks an exact-source Lean proof; neither it nor the
unchanged replay is claimed dual-gate verified. No emitter change or exemption.

## December20: an external contract must be encodable before composition

### See it how it is
**Tested:** generic next head/tail/empty contract attempts r1-r6 fail before a
positive proof. Mutable receiver reads are unsupported in pure postconditions;
old(receiver) also moves a non-Copy mutable reference, and an impl spec for the
default ExactSizeIterator len method is rejected. Sources/diagnostics are retained
in `docs/evidence/1737/prusti-next-20261220`. Governed read-only advice proposed
length/snapshot patterns; testing did not establish them. Existing Vec clients
still pass with overflow checks (j261220015613581-3106570-0).

### See it better than it is
**Construal:** investigate the encoder and split a nested quantifier before
trying several equivalent snapshot spellings. Source inspection identifies the
pure versus impure context distinction, but it is not a proved root cause for
all diagnostic paths. A passing smaller client cannot establish loop ownership.

### Make it how you see it
Completed: explicit unsupported feature probe, retained hypotheses and negative
results, baseline rerun, and optional std-contract import in sync materializer.
Open on #1737: unchanged replay application result, a supported next contract,
carried-Vec loop invariant and first-error return/state proof with negation.
No production emitter, trust-gate or permission change. Exact-source Lean remains
missing for this diagnostic crate; prior model proofs are separate evidence.

**Tested follow-through:** unchanged sync+Vec j261220020501847-3153280-0
still reports the permission internal diagnostic plus two capacity-precondition
failures. Final existing client baseline+two failing negations pass their check
(j261220020910150-3183864-0, overflowON). A Rust regression checker compares all
four old-mode files against the pinned previous generator and erases the three
new harness-only imports/feature lines exactly. Next work must isolate a supported
mutable-receiver trait spec before claiming a head/tail or first-error proof.

## December20 receiver isolation: absence of a verifier is a different result

### See it how it is
**Tested:** startup on the inherited exact tool path exits127 because the
cargo-prusti target is missing (trs j261220032637789-3750102-0). No annotation
was encoded. Added a small Rust receiver probe separating inherent, generic
trait, match and quantifier forms. Its four ordinary Rust tests pass on six
concrete inputs each (j261220033911634-3841947-0); that does not make any
specification accepted. Exact evidence: docs/evidence/1737/prusti-receiver-20261220.

### See it better than it is
**Construal:** retain separate status for unavailable tool, unsupported encoding,
verification failure and semantic negation rejection. Inspect the exact wrapper
first; do not repeat unrelated recovery scans or rebuild a shared verifier in a
research lane. Runtime witnesses can reject operational mistakes but cannot
prove a postcondition that the compiler erased.

### Make it how you see it
Completed: source isolation and runtime witnesses; missing tool reported on1737.
Open on the same activity: obtain the current documented Prusti path, run each
feature's positive then semantic negation, and return to unchanged replay
ownership/capacity and first-error semantics. Exact-source Lean and full
refinement acceptance remain open. No production or permission boundary changed.

**Tested follow-through:** j261220035842813-4000828-0 passes unchanged replay's
six existing tests and materializer source-identity checks. Its separate
no-increment mutant compiles and fails all four receiver assertions, which
establishes runtime test sensitivity only. A Rust compiler erasing annotations
must never be mistaken for the verifier accepting them. Exact Prusti negation
controls remain unrun until the tool path is restored.
