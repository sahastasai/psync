# #1845: one Rust self-check command for the replay review controls

`scripts/charon/replay_emitted/selfcheck1845.rs` runs the #1833/#1837 review controls as one command:

```
selfcheck1845 FRESH_OUT REPO SAVED_REPLAY_OUTPUT [RUSTUP]
```

`trs` must be on `PATH`. Exit 0 means every stage passed. Exit 1 means a stage failed; see
`FRESH_OUT/RESULT.tsv` and the receipts kept for that stage and every earlier one. Exit 2 means
the run was refused before `FRESH_OUT` was created.

This is a diagnostic acceptance check, not a proof. The host-tool Prusti and Lean labels from
#1833/#1837 are unchanged.

## Baseline (from #1837)

The #1837 baseline was a series of manual commands. Twice the record went wrong. A job
assumed `/bin/bash` was available and failed with exit 127 after scheduler admission. A
stale checkpoint left out a positive replay that had finished. No speedup is claimed: the
compile stages cost the same either way, and their time is dominated by the wait for
scheduler admission.

## Results

All runs used one binary (sha256 `d04a7dc1…bc5adc`). A rebuild of the committed source under
trs (job `j261222174258837-1687722-0`) gave a byte-identical binary (**tested**).

| run | what | result |
|---|---|---|
| r1 (`run-r1-RESULT.tsv`) | first fresh run, commit `5622555` | FAIL at `audit` (exit 101): working-directory defect, see below |
| r2 (`run-r2-RESULT.tsv`) | fresh positive run, commit `6733cb2`, saved output `/mnt/ssrhdd/tmp/panini1837-replay-r1` | **PASS**: 11/11 stages, 658.4 s |
| nonzero (`control-nonzero-RESULT.tsv`) | `RUSTUP=/run/current-system/sw/bin/false` | exit 1, `FAIL fmt`, receipt kept, no later stage |
| refusals (`controls-refusal.tsv`) | missing executable / existing output / output under `$HOME` | each exit 2; no output created; existing sentinel kept |

These are the r2 stage summaries (**tested**, from the stage `stdout`):
- `unit`: 5 passed;
- `audit`: 60 compiler receipts, 15 versions, 2 exact diagnostics, 4 offline overflow contexts, 55 hash readbacks;
- `receipt-mutants`: 10 corrupt-receipt controls;
- `refusals`: existing, dangling, wrong-archive and relative outputs;
- `prerequisite-mutants`: the tool-hash and source-hash mutants are refused before any output;
- `env-transport`: the inherited `RUSTFLAGS` exits 0 and the explicit one exits 101, as expected.

r2's stage timings are wall time and include the wait for trs admission; `compile-env1837`
took 325 s because the memory cap was full. They are **measured**, not a benchmark.

The driver's own controls are **tested**:
- 6 unit tests pass under `-Dwarnings`, and CI runs them;
- the mutants remove three behaviours: stopping on failure, preflight, and the
  ancestor-config check. Each mutant fails exactly the one test that matches it.

## Finding: the working directory was a hidden input (tested, fixed)

`audit1833` reads `docs/evidence/1813` relative to the directory it runs in. The manual
checks always started from the repository root, so this was never written down, and r1
failed at that point. Stages now run with their working directory set to `REPO`. The test
`stages_run_in_the_given_working_directory` pins this. See
`learning/selfcheck-implicit-cwd-1845.md`.

## Limits

- The driver orders the existing controls and records their receipts. It isolates nothing
  beyond what each control already isolates. There is still a window between checking and
  running (construal).
- The ancestor Cargo-config check uses only the path of `FRESH_OUT`. Each control keeps its
  own check of its working directory.
- The run was not reviewed independently or checked in hosted CI.
