# A count in prose went stale under a gate that checked names: proved.md said 243, verify/ has 256

## See it how it is

Board #759 asked for a fact check of `book/src/safety/proved.md`. Its opening sentence said
"psync's repository holds 243 theorems". `scripts/theorems.py --check` passed (rc 0) and
reported 256 hand-written theorems, 0 missing, 0 stale (github/main 8ed68f0, review
`/mnt/ssrhdd/handoff/vyasa-review-proved-counts.md`). The checker compared the theorem names
in the chapter against `verify/`. It never read the number. Each new theorem added a name, so
the name check stayed green while the sentence fell further behind.

Fix (board #765): the chapter now says 256. `--check` also reads every "holds N theorems" in
the chapter and fails unless N equals the count it found. It also fails if that sentence is
missing, so rewording the chapter cannot turn the check off silently. Tested on 545ed1e:
- with 243, rc 1 ("says it holds 243 theorems, verify/ has 256");
- with 256, rc 0;
- with a 255 mutant, rc 1.

CI already runs `python3 scripts/theorems.py --check` (`.github/workflows/rust.yml:41`).

## See it better than it is

Any number in the book that a script can count should be counted by the script that
guards that part of the book. Here the checker and the sentence were already in the same file,
so adding the number to the check cost seven lines. The number could have been gated when the
sentence was first written.

## Make it how you see it

- Done: the count gate is in `scripts/theorems.py --check`, and CI runs it.
- Next action: other counts in the book, such as the Schedule.lean theorem count and the
  certificate totals, should get the same treatment when a check already reads their source.
  Record each one you find on the board rather than fixing it out of scope.
