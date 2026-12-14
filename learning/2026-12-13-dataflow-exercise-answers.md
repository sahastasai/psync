# Dataflow exercise answers, checked against the example

Board #1430 (fallback). The effects audit (2026-12-13-effects-exercise-answers.md) found one wrong answer;
this pass ran the same check on `book/src/foundations/dataflow.md` exercises 1-4.

## See it how it is: verified
- Exercise 1: inserting `let n = h2 + 1;` between `n2` and `n3` in a scratch copy of
  `psync-graph/examples/dataflow.rs` adds exactly one edge, `n1 -> n` (reads `h2`); levels: 0 = n0||n1||n4,
  1 = n2||n3, 2 = n5. Still 3 levels. The answer holds. The scratch edit was reverted (cmp equal).
- Exercise 3: the live-on-entry sets printed by the example give `s` in bb1 (`{i, s, v}`) but not bb0 (`{v}`). Holds.
- Exercise 4: `--forward` gives the same live sets and 3 rounds; the backward run gives 2. Holds.

## Not verified
- Exercise 2 is a conceptual answer about `x.push` (not in the example).
- Exercise 5 is a hypothetical three-node fusion case; the plan rule it cites was not re-read in this pass.

## See it better than it is
The book's own `hoisted` example is the authority: changing it in a scratch copy and rerunning answers the
"which edges appear" question faster than reasoning from the rule.

## Answer 5 (chain fusion counterexample)
Checked against `plan` in psync-graph/src/schedule.rs:161-185. For `k → r`, `succs[k] = {r, m}`, so the
single-successor case fails; the second case needs `!k.awaits` (true) and `m` reachable from `r`
(false: `m` reads only `k`). So `plan` does not fuse, and the answer's rule ("only when `u` does not
await and `w` would wait for `v` anyway") matches the code comment and condition. Status: read
against the code, no new test (no plan-level unit test covers this case yet; a follow-up could add one).

## Make it how you see it
- Answer an exercise about the book's example by editing a scratch copy and rerunning it.
- A plan-level unit test for the `k → r`, `k → m` case would turn Answer 5 from read into tested.
