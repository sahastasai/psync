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
