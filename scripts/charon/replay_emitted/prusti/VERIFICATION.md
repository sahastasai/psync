# Diagnostic library contracts (#1737)

This separate research probe supplies explicit trusted external contracts for
`Vec<T,A>::push`, `Vec<T,A>::into_iter` and `IntoIter<T,A>::as_slice`. Existing
Prusti standard-library slice/length/index contracts are also trusted. These are
assumptions about std, not verified implementations. Push must preserve every
previous element and append exactly the supplied value; into_iter must preserve
the complete sequence. Allocation failure and invalid/unsafe values are outside
this successful-call contract. Overflow checking must stay enabled.

The two client functions check an appended value and length, then transport the
property through into_iter. Feature `vacuity` asserts the negation of the last
value property in each client and must fail after a passing positive control.
No result for this probe establishes the unchanged emitted replay's mutable-loop
permission invariant, a complete first-error contract, or whole-emitter gen_ok.

**Prusti: pass for these two clients**, overflowON, r3 positive exit0; feature
`vacuity` exit101 reports exactly two assertion verification errors at the two
negated value properties. Evidence and exact commands:
`docs/evidence/1737/prusti-vec-20261219/README.md`.
**Lean: missing for this diagnostic crate's exact source.** The related model
lemma `push_ok` states append and preservation, but is not an extraction of these
client functions. This probe is not a dual-gate verified Rust deliverable. The local absolute dependency
identifies the installed tool's paired contracts; it is not a portable release.

## December20 next-contract investigation (partial)

Feature `next-probe` enables the candidate generic `Iterator::next` extern
contract and its nonempty/empty clients. **Prusti: unsupported**, not a passing
proof: current implementation rejects mutable receiver dereference while encoding
its postconditions; six attempts are retained in
`docs/evidence/1737/prusti-next-20261220/`. No failed positive is a vacuity result.
The feature is diagnostic isolation, not a skipped acceptance gate: unchanged
replay acceptance still requires a positive proof and failing semantic negations.
Default Vec clients were rerun with overflow checks and pass (job
j261220015613581-3106570-0). Their exact-source Lean gate remains missing.

`sync_probe ROOT OUTPUT VEC_CONTRACT_SOURCE` now materializes the same synchronous
source with those std contracts imported in a separate module. Original mode is
retained. The replay include and runtime definitions are unchanged; imports and
a compiler feature are added only to the diagnostic harness. Full replay
permission/semantic verification remains pending; no function is marked trusted.

**Updated application result:** unchanged sync+Vec job
j261220020501847-3153280-0 exits101: carried-Vec permission internal diagnostic
and two capacity-precondition failures remain. Final client control+two negations
pass their check (j261220020910150-3183864-0); no replay contract acceptance.
The optional materializer/checker Rust sources also lack exact-source Lean proofs;
they are tested research tools, not dual-gate verified deliverables.
