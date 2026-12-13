# Doc Lean cites are checked, not trusted (#1379)

## See it how it is
The loops chapter cites Lean names with line numbers, e.g. `upTo f n` (Loops.lean:45).
Line numbers drift whenever a file above them is edited; the last pass (#1374) checked
cited names by an ad-hoc command that was not kept.

## See it better than it is
A check that runs in CI on every push makes a stale cite fail the build instead of misleading a reader.

## Make it how you see it
`scripts/check-doc-lean-cites.sh` (CI step in rust.yml): every "`name …` (File.lean:N)" cite
must land on a line of verify/File.lean that declares `name`. Tested: 3 cites resolve (rc0);
shifted line, swapped name and missing file each rc1; a doc with no cites rc2.
Limit: only the `(File.lean:N)` form is checked; bare backticked names are not.

## Follow-up (#1383): file names too
A sweep of the loops chapter's backticked names found every `File.lean` real, but only line
cites were gated. The script now also fails on any backticked `File.lean` or `verify/File.lean`
in docs/**/*.md that does not exist (29 names today). Mutants: bare and `verify/`-prefixed
missing names rc1; good names rc0; stale line cite still rc1. Limit: theorem names cited in
prose without a line number stay unchecked; they are the next candidates if renames recur.

## Follow-up (#1387): names in Lean context
A naive survey of all 284 backticked tokens in docs/ left 147 unresolved, mostly Rust names,
keywords and file names: too noisy to gate. Scoping to lines that name a `.lean` file leaves
47 tokens; dropping 1–2 character tokens (bound variables `i`, `n`, `s0`) leaves 41, all of
which resolve once structure fields (`step_ok`) count as declarations. The script now fails on
any such undeclared name. Mutants: misspelled theorem and misspelled field rc1; the same name
on a line without a `.lean` reference is out of scope (rc0, by design). Limit: matching is by
last dotted component across all of verify/, not per cited file.

## Follow-up (#1391): the gate's mutants are now a committed test

- **See it how it is.** #1379/#1383/#1387 checked their mutants by hand, so a later edit could make the gate vacuous unseen. The first fixture run failed: the "out-of-scope" prose line said "no .lean file", which itself matches the `.lean` scope filter.
- **See it better.** Commit the mutants with the gate, from the first PR.
- **Make it so.** `scripts/test-check-doc-lean-cites.sh` (CI step after the gate): 7 cases on a fixture verify/+docs tree, a valid pass, stale line, wrong name, missing file, misspelled field, scope flip and no-cites exit 2.

## Follow-up (#1397): should names resolve only in the file named on the same line?

- **See it how it is.** #1387 left a limit: a Lean-context name may be declared anywhere in verify/. Tightening it seemed the natural next step. **Measured** on docs/: 41 names, 39 resolve in a `.lean` file named on their own line, and 2 don't: `guard_silent_model` and `OpCfg` (loops chapter, lines 103 and 106). Both are right. The line says "the Exits.lean pattern" and "Exits.lean's own sense", so the file is context there, not the source. A per-file rule would reject correct prose.
- **See it better.** "The line names File.lean" was being taken for "the line's names are declared in File.lean". Only the `(File.lean:N)` cite form states the source, and that form is already checked exactly. Measuring first kept a false-positive gate out of CI.
- **Make it so.** No change to the gate. Self-test case 7 pins the decision: a name declared in another verify/ file passes on a line that mentions Loops.lean. If a future change makes the rule per-file, that case fails and the change has to say why.
