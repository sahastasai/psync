# A manual check's working directory is an input (#1845)

## See it how it is

**Problem.** The #1837 review controls were a list of manual commands: format, three
`-Dwarnings` compiles, the replay unit tests, `audit1833` (audit, receipt mutants, output
refusals, prerequisite mutants) and `env1837`. One assumed `/bin/bash` path failed with 127
only after scheduler admission, and a stale checkpoint omitted a completed positive replay.

**Solution.** `scripts/charon/replay_emitted/selfcheck1845.rs` runs those controls in order.
It checks every pre-existing executable is absolute and runnable before creating any output,
reserves `FRESH_OUT` atomically (refusing existing, dangling, relative and ancestor
`.cargo/config` paths), writes `command`, `exit`, `stdout`, `stderr` and `elapsed-ms` per
stage, and stops at the first unexpected status while keeping earlier receipts.

**What the first fresh run showed (tested).** Run r1 passed six stages and failed at `audit`
(exit 101): `audit1833` reads `docs/evidence/1813` relative to its working directory. Every
manual run had been started from the repository root, so the dependency was never written
down. The driver now runs each stage with working directory `REPO`; the unit test
`stages_run_in_the_given_working_directory` pins it.

**Assumption taken for a fact.** "The command line is the whole invocation." The working
directory was a hidden argument.

## See it better than it is

Before automating a manual procedure, ask: *what did the shell supply that the command line
does not show?* Working directory, environment and ancestor configuration files (#1837 F1)
are the usual answers. Running the new driver once from a different directory would have
found this before the 9-minute compile chain did.

## Make it how you see it

- Done: stages run in `REPO`; test pinned; CI runs the driver's unit tests.
- Done: three mutants (no stop on failure, no preflight, no ancestor check) each fail
  exactly their matching test.
- Accepted limit: the driver is a diagnostic sequencer, not a sandbox. Environment
  isolation is what each control already provides; no proof claim, and host Prusti/Lean
  labels are unchanged.
