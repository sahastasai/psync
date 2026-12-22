# Missed: compiler transport path

**Measured:** first owned job j261222130510785-3698773-0 reached admission after
shared memory waiting, then127: `rustup: command not found`. No Rust compilation
or test ran; retain build-test.log and exclude it from passing evidence.

**Assumed:** a bare rustup was on the trs job PATH. The shell also has no bare
rustup; /run/current-system/sw/bin/rustc is1.95.0. The canonical recorded Prusti
launcher explicitly prepends its Nix-store rustup path and selects nightly.

**Question that would catch it:** what executable does this transport resolve?
Use that exact existing launcher path for compilation; do not install, repair or
replace tools. The command still selects nightly2026-08-15. Retest under trs.

# Missed: compiler status is not Cargo status

**Measured:** the first full capture j261222132502247-3842286-0 returned the
intended identity0 and false-assertion101. The new orchestrator then1 at its
compiler-record audit. Current and baseline1816 restored captures each contain
59compiler exit0 and1compiler exit1; the latter is the negation fixture.
The first new audit accepted compiler101 instead, conflating it with Cargo.
The separately authored audit shared that assumption and was not an agent review.

**Question that would catch it:** whose status is this, at which boundary?
Require exactly one compiler1 at the exact negation fixture, no failed dependency
compiler, and the unchanged Cargo101 diagnostic at src/lib.rs:9:20. All other
compiler statuses fail. Retain r1 as failed orchestrator acceptance even though
formal expectations passed; rerun final candidate in a fresh output.

# Missed: Cargo tree and check arguments differ

**Measured:** r2 orchestrator accepted the exact final diagnostic. The first
independent audit failed its flag check: installed cargo-prusti forwards
--offline/--locked to `check`, while its `tree` query inherits
CARGO_NET_OFFLINE=true instead. Both contexts have overflow=true and offline=true.
No verifier failure or online access is inferred from tree's absent CLI flags.

**Assumed:** tree/check receive identical arguments. **Question:** which policy
is represented by arguments and which by environment at each invocation?
Corrected independent audit requires exactly one tree and check, offline/overflow
in both contexts, plus --offline/--locked on check. Retain failed audit log;
recompile and rerun the audit. No production checker/policy is changed.

# Missed: Cargo probes use plain rustc

**Measured:** corrected audit job j261222140320952-4143109-0 stopped101 because
it assumed all60compiler records hash Prusti's rustc. The current capture has
50Prusti-rustc records and10plain-nightly-rustc probes (2080c4d7...), also visible
in1816 baseline evidence. These process roles are distinct.

**Question:** what actually runs before the verifier-specific path is selected?
The audit now checks the two recorded baseline compiler hashes and binds the
first hash row's path to the first exact argv item. Unknown hashes still fail.
The compiler-hash mutant selects a real Prusti row. Retain independent-r3.log
as a failed audit; rerun all independent controls. This adds no trust declaration
and does not change the successful formal candidate or its guards.

**Missed edit transport:** an exact-text patch failed to match rustfmt's layout,
but the shell continued and queued independent-r4 against unchanged audit code.
It is excluded from passing evidence. Apply and inspect the actual source diff
before launch, and stop the shell on failed edits. The corrected patch also
selects an exit0 Prusti record for the exit-code mutant, rather than relying on
directory iteration order.
