# Merging the Dec 4-5 stack: generated theorems named in the book (#502)

## See it how it is
Main (0538b17) listed the generated `lN_loopHindB` theorems by name in `safety/proved.md`. The
stack (8181614) moved `CharonGraph/Chains/Late/Loops.lean` into `theorems.py`'s `GENERATED`
set. Each side passed `theorems.py --check` alone (250 and 249 theorems, 0 stale). Merged, the
check reported 18 stale names: they were real theorems, but in files the check no longer read.

## See it better than it is
Two separate questions were answered by one set: "which theorems must the book name?" (only the
hand-written ones) and "which names in the book are real?" (any theorem in verify/). The stale
check now reads the generated files too, so main's more specific table stays, and a truly stale
name still fails (mutant `l14_loopHindZ` was reported).

## Make it how you see it
- When a merge breaks a check that passed on both parents, find the set the two sides changed in
  different directions before editing either side's prose.
- Never run `git checkout <rev> --` without a path: it switches HEAD (it did here; restored at once).
