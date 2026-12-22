# Theorems added on a branch were missing from the book (#1656)

## See it how it is
After merging hub main into `claude/psync-p3-loops-5`, `scripts/theorems.py --check` failed with
60 Loop* theorems missing from `book/src/safety/proved.md`. The same check also failed on loops-5,
so the merge did not cause it: the theorems in nine files (LoopAdjacent, LoopPipe*, LoopSlot*) had
been committed without book rows. I added one section per file, with each row taken from the
theorem's docstring or, if it had none, from its Lean statement. Check rc0; deleting one row
makes it fail (rc1).

## See it better than it is
The check runs in CI, but the loops branches were pushed without running it locally, so the gap
grew file by file. Running `scripts/theorems.py --check` with every new Lean file would have kept
each change to a few rows.

## Make it how you see it
Before pushing a Lean file on a loops branch, run `python3 scripts/theorems.py --check` and add
the book rows in the same commit.
