# Exercise answers drifted from the reports they predict (Sarasvati #1804)

## See it how it is
The #1668 audit ran `psync-expand` on book exercises at main 79f3938 and found three answers
that no longer matched the report: `guide/explain.md` omitted the spec provenance
(``spec: `effects(..)` in the attribute``) on each node; `internals/access.md` answer 4 gave a
level line (`n0->n3 || n1->n2 || n4`, then `n5 || n6`) the scheduler never prints; and
`internals/classification.md` answer 3 counted lines from `async fn` (the tool counts file
lines from the attribute) and placed the lock beside `to_uppercase` (it runs beside `one` and
`k->two`; `to_uppercase` has level 0 alone). Fix: copy the actual report lines. Between 79f3938
and main 07c6ca5 only `psync-graph/src/tests.rs` changed, so the saved reports still apply.

## See it better than it is
A correct edge set was taken for a correct level line; levels come from the scheduler, not from
the edges alone. Answers should quote the report, not paraphrase a prediction of it.

## Make it how you see it
- Done here: the three chapters now quote the report.
- Open (no activity yet): a test that runs each exercise through `psync-expand` and compares the
  quoted lines, so the book cannot drift silently. Evidence of the drifts:
  `/mnt/ssrhdd/handoff/vyasa-1668-evidence/review-ledger.md` (f4c41e3).
