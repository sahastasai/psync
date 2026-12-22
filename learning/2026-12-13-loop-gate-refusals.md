# Test what a proof gate refuses

## See it how it is

Sarasvati #1517 is authorized infrastructure fallback after the lane queue became
empty. #1509 established two real Lean source-mutation results, but a successful
run alone did not exercise the gate's refusal paths. The question was whether
an unrelated error or an unexpectedly passing mutant could be accepted.

Added one Rust integration fixture using the existing bounded subprocess runner.
It copies the actual gate and Lean sources; fake lake output isolates acceptance
logic. One success and nine refusal scenarios require the expected process result
and agreement of the success marker. The success case also requires all five logs.

**Tested:** `trs` job `j261213142953642-2425147-0`, interactive 2 GiB/2 CPU,
exit 0: `rustc --edition=2024 --test tests/lean_gates.rs` followed by the compiled
suite with `--nocapture`; 9/9 tests passed, `GATE_FIXTURES_1517_PASS`.
Log: `/mnt/ssrhdd/handoff/panini/c1517/tests.log`.

**Construal:** these fixtures reduce the chance of accepting unrelated failures.
They do not prove the shell implementation correct for arbitrary output.
Prusti: missing for the filesystem/process fixture harness; not a verified Rust
host-tool deliverable. Lean: no new theorem, and no new elaboration claimed.
The real proof run remains #1509's evidence, independent of these fake outputs.

## See it better than it is

Ask which conjunct a success run leaves untested. Explicitly challenge successful
controls, exact reports, both mutant exit statuses, file identity, theorem range,
and missing diagnostics. Reuse real source anchors so drift fails the fixture.

## Make it how you see it

Completed the ten-case matrix and scope documentation. Existing Rust CI discovers
the integration test without a new job or weaker gate. No production semantics,
proof statement, quota configuration or startup changed. Accepted limit: synthetic
diagnostics exercise the harness; they cannot replace the real Lean CI job.
