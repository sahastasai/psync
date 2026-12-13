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
