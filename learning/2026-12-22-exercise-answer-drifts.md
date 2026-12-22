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
- Follow-up #1805: a test that runs each exercise through `psync-expand` and compares the
  quoted lines, so the book cannot drift silently. Evidence of the drifts:
  `/mnt/ssrhdd/handoff/vyasa-1668-evidence/review-ledger.md` (f4c41e3).

### #1805 bounded follow-through

**Tested:** the first green candidate (`af11417`, trs
`j261222045844021-3429128-0`) passes seven Rust CLI/Markdown tests, the 80-test
no-feature analyzer and 105-test CLI analyzer, and the full book check (65 pages,
27 adjacent reports, three quoted-output blocks). The added controls and final
receipt are recorded in `docs/research/exercise-answer-drift-1805.md`.
`psync-graph/tests/book_answers.rs` reads actual listings and checks selected
facts for access, classification, report reading, schedule variants, patterns
answer 1 and the ordered-chain example in proofs answer 5. It runs in CI and
`scripts/check-book.sh`. The pattern answer now fixes its standalone source
layout, and the proof question distinguishes distinct chains from ordered
operations within one chain. The theorem itself is unchanged.

**See it better (construal):** a test that fails to compile is not a rejected
manuscript. The first harness build failed E0277 and was corrected before the
five-pass/one-missing-source baseline was interpreted. Source presence and
line layout are part of reproducibility, not evidence of a wrong runtime result.

**Open:** #1805 still owns the broader exercise inventory. Many answers require
compiler facts, runtime execution or proofs rather than `psync-expand` alone.
The new explicit test cases do not establish whole-book exercise coverage.
Continue with the unselected report claims listed in the acceptance record;
publication remains separately blocked on #151. No new formal property or
deployment is claimed.
